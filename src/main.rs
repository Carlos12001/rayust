// SPDX-License-Identifier: GPL-3.0-or-later

//! Animations over your windows while you are away from the keyboard.

mod app;
mod config;
mod desktop;
mod overlay;
mod scene;
mod service;
mod theme;

use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, ErrorKind, Write as _};
use std::process::ExitCode;
use std::time::Duration;

use clap::builder::styling::{AnsiColor, Style, Styles};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};

use crate::app::Trigger;
use crate::config::{Config, Setting};

// The colors of cargo. They are named, not fixed, so each terminal shows
// them in its own palette.
const HEADER: Style = AnsiColor::BrightGreen.on_default().bold();
const LITERAL: Style = AnsiColor::BrightCyan.on_default().bold();
const PLACEHOLDER: Style = AnsiColor::Cyan.on_default();
const ERROR: Style = AnsiColor::BrightRed.on_default().bold();
const INVALID: Style = AnsiColor::BrightYellow.on_default().bold();

const STYLES: Styles = Styles::styled()
    .header(HEADER)
    .usage(HEADER)
    .literal(LITERAL)
    .placeholder(PLACEHOLDER)
    .error(ERROR)
    .valid(LITERAL)
    .invalid(INVALID);

const TEMPLATE: &str = "\
{about-with-newline}
{usage-heading} {usage}

It draws on a transparent layer above the windows. Clicks go through it,
and it never reads what you type: the desktop only tells it that you are
away or back.

{all-args}{after-help}";

/// A title, and its lines: what to type and what it means.
type Section = (&'static str, &'static [(&'static str, &'static str)]);

const SETTINGS: Section = (
    "Change a setting",
    &[
        ("rayust set idle_seconds 60", "Seconds away before it shows"),
        (
            "rayust set fps 30",
            "Frames per second; fewer use less energy",
        ),
        (
            "rayust set always on",
            "Show it all the time; off: only when away",
        ),
        (
            "rayust set on_battery off",
            "Hide it on battery power; on: show it",
        ),
        (
            "rayust set mode light",
            "Colors: light, dark, or auto as the desktop",
        ),
        (
            "rayust set theme fireflies",
            "What to show; 'rayust themes' lists them",
        ),
        ("rayust fps 30", "The same without 'set', for any of them"),
    ],
);

const SECTIONS: [Section; 5] = [
    SETTINGS,
    (
        "Files",
        &[
            ("~/.config/rayust/config.toml", "Settings; optional"),
            ("~/.config/rayust/themes/NAME/", "Your own themes"),
        ],
    ),
    (
        "Environment",
        &[
            ("XDG_CONFIG_HOME", "Used instead of ~/.config"),
            ("WAYLAND_DISPLAY", "The Wayland session to draw on"),
            ("NO_COLOR", "Set it to see this help without colors"),
        ],
    ),
    (
        "Exit status",
        &[("0", "Success"), ("1", "Error"), ("2", "Wrong usage")],
    ),
    (
        "Examples",
        &[
            ("rayust on", "Start the program"),
            ("rayust startup on", "Start it with each session"),
            ("rayust toggle", "Show it now; again to stop"),
            ("rayust preview -s 30", "See it for 30 seconds"),
        ],
    ),
];

/// Animations over your windows while you are away from the keyboard
#[derive(Parser)]
#[command(
    version,
    styles = STYLES,
    help_template = TEMPLATE,
    after_help = sections(&SECTIONS),
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start the program in the background
    On,
    /// Stop the program: nothing is left running
    Off,
    /// Show it now and stay, or go back to only when away
    Toggle,
    /// Choose whether the program starts with the session
    Startup {
        /// Start it with the session, or not
        state: Switch,
    },
    /// Show whether it is on, and the settings
    Status,
    /// List the themes there are, yours too
    Themes,
    /// Change a setting: rayust set NAME VALUE
    #[command(
        arg_required_else_help = true,
        after_help = sections(&[SETTINGS]),
    )]
    Set {
        /// Setting to change
        setting: Setting,
        /// New value
        value: String,
    },
    /// Show a theme now, for a few seconds
    Preview {
        /// Theme to show, instead of the one in the settings
        theme: Option<String>,
        /// How long to show it
        #[arg(short, long, default_value_t = 15)]
        seconds: u64,
    },
    /// Wait in this terminal, without the service
    Run,
}

/// A choice between two states.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Switch {
    On,
    Off,
}

/// The rest of the help, with the same colors as what clap writes.
fn sections(sections: &[Section]) -> String {
    let mut help = String::new();
    for (title, lines) in sections {
        let width = lines.iter().map(|(name, _)| name.len()).max();
        let width = width.unwrap_or_default();
        // Writing to a string does not fail.
        let _ = writeln!(help, "{HEADER}{title}:{HEADER:#}");
        for (name, meaning) in *lines {
            let _ = writeln!(
                help,
                "  {LITERAL}{name}{LITERAL:#}{:1$}  {meaning}",
                "",
                width - name.len()
            );
        }
        help.push('\n');
    }
    help.trim_end().to_owned()
}

/// Print a result.
///
/// Unlike `println!`, it does not fail when the reader has already gone, as
/// in `rayust status | head -1`.
fn print(text: &str) -> io::Result<()> {
    match writeln!(io::stdout(), "{text}") {
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::On => {
            // A wrong setting is told here, not only in the journal.
            Config::load()?;
            service::turn_on()
        }
        Command::Off => service::turn_off(),
        Command::Toggle => {
            // When it is off there is nothing on the screen, so show it.
            let always = !(service::is_on()? && Config::load()?.always);
            let value = if always { "on" } else { "off" };
            config::set(Setting::Always, value)?;
            service::turn_on()?;
            service::reload()?;
            let text = if always {
                "always: shown all the time".to_owned()
            } else {
                let seconds = Config::load()?.idle_seconds;
                format!("idle: shown after {seconds} s without input")
            };
            Ok(print(&text)?)
        }
        Command::Startup { state } => service::set_startup(state == Switch::On),
        Command::Status => {
            let word = |on| if on { "on" } else { "off" };
            Ok(print(&format!(
                "program: {}\nstartup: {}\n\n{}",
                word(service::is_on()?),
                word(service::is_startup()?),
                Config::load()?
            ))?)
        }
        Command::Themes => Ok(print(&theme::names()?.join("\n"))?),
        Command::Set { setting, value } => {
            config::set(setting, &value)?;
            service::reload()
        }
        Command::Preview { theme, seconds } => {
            let mut config = Config::load()?;
            if let Some(theme) = theme {
                config.theme = theme;
            }
            app::run(config, Trigger::Now(Duration::from_secs(seconds)))
        }
        Command::Run => {
            let config = Config::load()?;
            let trigger = if config.always {
                Trigger::Always
            } else {
                let seconds = config.idle_seconds.into();
                Trigger::Idle(Duration::from_secs(seconds))
            };
            app::run(config, trigger)
        }
    }
}

/// Add the word `set` when the command is the name of a setting.
fn with_set(mut arguments: Vec<OsString>) -> Vec<OsString> {
    let is_setting = arguments
        .get(1)
        .and_then(|name| name.to_str())
        .is_some_and(|name| Setting::from_str(name, false).is_ok());
    if is_setting {
        arguments.insert(1, "set".into());
    }
    arguments
}

fn main() -> ExitCode {
    let arguments = with_set(env::args_os().collect());
    let Some(command) = Cli::parse_from(arguments).command else {
        // A failed write means nobody is reading, so there is no one to tell.
        let _ = Cli::command().print_help();
        return ExitCode::SUCCESS;
    };
    match run(command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rayust: error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_defined() {
        Cli::command().debug_assert();
    }

    #[test]
    fn the_word_set_can_be_left_out() {
        let line = |words: &str| {
            words.split(' ').map(OsString::from).collect::<Vec<_>>()
        };
        for (typed, meant) in [
            ("rayust mode light", "rayust set mode light"),
            ("rayust idle-seconds 9", "rayust set idle-seconds 9"),
            ("rayust set fps 30", "rayust set fps 30"),
            ("rayust preview snow", "rayust preview snow"),
            ("rayust", "rayust"),
        ] {
            assert_eq!(with_set(line(typed)), line(meant));
        }
    }

    #[test]
    fn the_help_fits_in_80_columns() {
        let help = Cli::command().render_help().to_string();
        assert!(help.contains("idle_seconds"));
        assert!(help.lines().all(|line| line.chars().count() <= 80));
    }
}
