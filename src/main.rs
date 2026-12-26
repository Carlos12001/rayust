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
pub const ERROR: Style = AnsiColor::BrightRed.on_default().bold();
pub const WARNING: Style = AnsiColor::BrightYellow.on_default().bold();

const STYLES: Styles = Styles::styled()
    .header(HEADER)
    .usage(HEADER)
    .literal(LITERAL)
    .placeholder(PLACEHOLDER)
    .error(ERROR)
    .valid(LITERAL)
    .invalid(WARNING);

const TEMPLATE: &str = "\
{about-with-newline}
{usage-heading} {usage}

It draws on a transparent layer above the windows. Clicks go through it,
and it never reads what you type: the desktop only tells it that you are
away or back.

{all-args}{after-help}";

/// A title and its lines: a name, its value if it takes one, and what it is.
type Section = (
    &'static str,
    &'static [(&'static str, &'static str, &'static str)],
);

const SETTINGS: Section = (
    "Settings",
    &[
        (
            "idle_seconds",
            "<SECONDS>",
            "Time without input before it shows [default: 30]",
        ),
        ("fps", "<NUMBER>", "Maximum frames per second [default: 60]"),
        (
            "always",
            "<on|off>",
            "Show it all the time, even on input [default: off]",
        ),
        (
            "on_battery",
            "<on|off>",
            "Show it on battery power [default: on]",
        ),
        ("mode", "<auto|dark|light>", "Colors to use [default: auto]"),
        ("theme", "<NAME>", "Theme to show [default: snow]"),
    ],
);

const SET_EXAMPLES: Section = (
    "Examples",
    &[
        (
            "rayust set mode light",
            "",
            "Use the colors for light desktops",
        ),
        ("rayust set always off", "", "Show it only when idle"),
        ("rayust fps 30", "", "The word 'set' is optional"),
    ],
);

const SECTIONS: [Section; 5] = [
    SETTINGS,
    (
        "Files",
        &[
            ("~/.config/rayust/config.toml", "", "Settings"),
            ("~/.config/rayust/themes/", "", "Your own themes"),
        ],
    ),
    (
        "Environment",
        &[
            ("XDG_CONFIG_HOME", "", "Used instead of ~/.config"),
            ("WAYLAND_DISPLAY", "", "Wayland session to draw on"),
            ("NO_COLOR", "", "Disable colors in the output"),
        ],
    ),
    (
        "Exit status",
        &[
            ("0", "", "Success"),
            ("1", "", "Error"),
            ("2", "", "Wrong usage"),
        ],
    ),
    (
        "Examples",
        &[
            ("rayust on", "", "Start it in the background"),
            ("rayust set idle_seconds 60", "", "Wait one minute"),
            ("rayust set theme fireflies", "", "Change the theme"),
            ("rayust preview snow -s 30", "", "Preview for 30 seconds"),
        ],
    ),
];

const SEE_ALSO: &str = "\
See 'rayust help <command>' for more information on a specific command.
Home page: <https://github.com/Carlos12001/rayust>";

/// Animations over your windows while you are away from the keyboard
#[derive(Parser)]
#[command(
    version,
    styles = STYLES,
    help_template = TEMPLATE,
    after_help = format!("{}\n\n{SEE_ALSO}", sections(&SECTIONS)),
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start in the background: show when idle, hide on input
    On,
    /// Stop the program
    Off,
    /// Set whether the program starts with the session
    Startup {
        /// Start it with the session, or not
        state: Switch,
    },
    /// Show the state of the program and its settings
    Status,
    /// List the available themes
    Themes,
    /// Change a setting
    #[command(
        arg_required_else_help = true,
        after_help = sections(&[SETTINGS, SET_EXAMPLES]),
    )]
    Set {
        /// Setting to change
        #[arg(hide_possible_values = true)]
        setting: Setting,
        /// New value
        value: String,
    },
    /// Show a theme now, for a fixed time, even on input
    Preview {
        /// Theme to show [default: the one in the settings]
        theme: Option<String>,
        /// Time to show it
        #[arg(value_name = "SECONDS")]
        #[arg(short, long, default_value_t = 15)]
        seconds: u64,
    },
    /// Do the same as 'on', but in the foreground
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
        let length = |name: &str, value: &str| {
            name.len() + usize::from(!value.is_empty()) + value.len()
        };
        let width = lines
            .iter()
            .map(|(name, value, _)| length(name, value))
            .max()
            .unwrap_or_default();
        // Writing to a string does not fail.
        let _ = writeln!(help, "{HEADER}{title}:{HEADER:#}");
        for (name, value, meaning) in *lines {
            let _ = write!(help, "  {LITERAL}{name}{LITERAL:#}");
            if !value.is_empty() {
                let _ = write!(help, " {PLACEHOLDER}{value}{PLACEHOLDER:#}");
            }
            let space = width - length(name, value);
            let _ = writeln!(help, "{:space$}  {meaning}", "");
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
            anstream::eprintln!("rayust: {ERROR}error:{ERROR:#} {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::process;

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
    fn the_manual_has_every_command_option_and_setting() {
        // An entry is a line in bold, with its description below after a tab.
        let manual = include_str!("../man/rayust.1.scd");
        let entries: Vec<_> = manual
            .lines()
            .zip(manual.lines().skip(1))
            .filter(|(line, next)| {
                line.starts_with('*') && next.starts_with('\t')
            })
            .map(|(line, _)| line.replace(['*', ','], " "))
            .collect();
        // An option may come after its short form; the rest come first.
        let has = |name: &str| {
            entries.iter().any(|entry| {
                let mut words = entry.split_whitespace();
                if name.starts_with('-') {
                    words.any(|word| word == name)
                } else {
                    words.next() == Some(name)
                }
            })
        };
        let mut cli = Cli::command();
        cli.build();
        for command in cli.get_subcommands() {
            let name = command.get_name();
            assert!(has(name), "{name} is not in the manual");
            for option in command.get_arguments().filter_map(|a| a.get_long()) {
                let option = format!("--{option}");
                assert!(has(&option), "{option} is not in the manual");
            }
        }
        for setting in Setting::value_variants() {
            let value = setting.to_possible_value().unwrap();
            let name = value.get_name();
            assert!(has(name), "{name} is not in the manual");
        }
        assert!(!has("nothing"));
    }

    /// `man/rayust.1` is kept in the repository, so that installing does not
    /// need `scdoc`. It has to be converted again after each change.
    #[test]
    fn the_converted_manual_is_up_to_date() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/man");
        let source = File::open(format!("{folder}/rayust.1.scd")).unwrap();
        let output = match process::Command::new("scdoc").stdin(source).output()
        {
            Ok(output) => output,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                eprintln!("skipped: scdoc is not installed");
                return;
            }
            Err(e) => panic!("cannot run scdoc: {e}"),
        };
        assert!(output.status.success());
        // The version of scdoc and the date change without a change here.
        let content = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|line| {
                    !line.starts_with(".\\\"") && !line.starts_with(".TH")
                })
                .map(str::to_owned)
                .collect()
        };
        let converted = String::from_utf8(output.stdout).unwrap();
        assert!(
            content(&converted) == content(include_str!("../man/rayust.1")),
            "run: scdoc < man/rayust.1.scd > man/rayust.1"
        );
    }

    #[test]
    fn the_help_fits_in_80_columns() {
        let mut cli = Cli::command();
        cli.build();
        let mut helps = vec![cli.render_help().to_string()];
        for command in cli.get_subcommands_mut() {
            helps.push(command.render_help().to_string());
        }
        for line in helps.iter().flat_map(|help| help.lines()) {
            assert!(line.chars().count() <= 80, "{line}");
        }
    }
}
