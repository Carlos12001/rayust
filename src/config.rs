// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings file, and where the program's files are.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{env, fmt, fs};

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use serde::Deserialize;

use crate::desktop::Appearance;
use crate::theme::Theme;

/// Which of a theme's two palettes to use.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The one that matches the desktop.
    Auto,
    Dark,
    Light,
}

/// The settings, with a default for each one missing from the file.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub idle_seconds: u32,
    /// Most frames per second; the screen may allow fewer.
    pub fps: u32,
    /// Show it all the time, not only when there is no input.
    pub always: bool,
    /// Whether to show anything while the laptop runs on its battery.
    pub on_battery: bool,
    pub mode: Mode,
    pub theme: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            idle_seconds: 30,
            fps: 60,
            always: false,
            on_battery: true,
            mode: Mode::Auto,
            theme: "snow".to_owned(),
        }
    }
}

impl fmt::Display for Config {
    /// Write the settings as they would be in the file.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mode = match self.mode {
            Mode::Auto => "auto",
            Mode::Dark => "dark",
            Mode::Light => "light",
        };
        writeln!(f, "idle_seconds = {}", self.idle_seconds)?;
        writeln!(f, "fps = {}", self.fps)?;
        writeln!(f, "always = {}", self.always)?;
        writeln!(f, "on_battery = {}", self.on_battery)?;
        writeln!(f, "mode = \"{mode}\"")?;
        write!(f, "theme = {}", toml::Value::from(self.theme.as_str()))
    }
}

impl Config {
    /// Read the settings file; a missing one means the defaults.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read or has a wrong setting.
    pub fn load() -> Result<Self> {
        let path = file()?;
        Self::parse(&read(&path)?)
            .with_context(|| format!("wrong setting in {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)?;
        ensure!(config.idle_seconds > 0, "idle_seconds must be 1 or more");
        ensure!(
            config.idle_seconds <= u32::MAX / 1000,
            "idle_seconds is too large"
        );
        ensure!(
            (1..=1000).contains(&config.fps),
            "fps must be from 1 to 1000"
        );
        Ok(config)
    }
}

/// The name of a setting, as it is in the file.
#[derive(Clone, Copy, Debug, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum Setting {
    #[value(alias = "idle-seconds")]
    IdleSeconds,
    Fps,
    Always,
    #[value(alias = "on-battery")]
    OnBattery,
    Mode,
    Theme,
}

impl Setting {
    fn key(self) -> &'static str {
        match self {
            Self::IdleSeconds => "idle_seconds",
            Self::Fps => "fps",
            Self::Always => "always",
            Self::OnBattery => "on_battery",
            Self::Mode => "mode",
            Self::Theme => "theme",
        }
    }

    /// Write a value from the command line the way the file needs it.
    fn literal(self, value: &str) -> Result<String> {
        Ok(match self {
            Self::IdleSeconds | Self::Fps => value
                .parse::<u32>()
                .with_context(|| format!("'{value}' is not a whole number"))?
                .to_string(),
            Self::Always | Self::OnBattery => match value {
                "on" | "true" => "true".to_owned(),
                "off" | "false" => "false".to_owned(),
                _ => bail!("'{value}' is not on or off"),
            },
            Self::Mode => {
                ensure!(
                    ["auto", "dark", "light"].contains(&value),
                    "'{value}' is not auto, dark or light"
                );
                toml::Value::from(value).to_string()
            }
            Self::Theme => toml::Value::from(value).to_string(),
        })
    }
}

/// Change one setting in the file, and leave the rest as it is.
///
/// # Errors
///
/// Fails when the value is wrong or the file cannot be written.
pub fn set(setting: Setting, value: &str) -> Result<()> {
    let literal = setting.literal(value)?;
    let path = file()?;
    let text = replace(&read(&path)?, setting.key(), &literal);
    let config = Config::parse(&text)?;
    Theme::load(&config.theme, &Appearance::default())?;
    write(&path, &text)
}

/// Put `key = literal` in place of the line of that key, or at the end.
///
/// The file has no sections, so every line is a setting or a comment.
fn replace(text: &str, key: &str, literal: &str) -> String {
    let new = format!("{key} = {literal}");
    let is_old = |line: &str| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim() == key)
    };
    let mut lines: Vec<&str> = text.lines().collect();
    match lines.iter().position(|line| is_old(line)) {
        Some(index) => lines[index] = &new,
        None => lines.push(&new),
    }
    lines.join("\n") + "\n"
}

fn file() -> Result<PathBuf> {
    Ok(dir()?.join("config.toml"))
}

/// Read a file; a missing one is empty.
fn read(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => {
            Err(e).with_context(|| format!("cannot read {}", path.display()))
        }
    }
}

/// Write a file, and its folder if it is missing.
///
/// # Errors
///
/// Fails when either cannot be written.
pub fn write(path: &Path, text: &str) -> Result<()> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, text))
        .with_context(|| format!("cannot write {}", path.display()))
}

/// The folder with the settings and the user's themes.
///
/// # Errors
///
/// Fails when neither `XDG_CONFIG_HOME` nor `HOME` is set.
pub fn dir() -> Result<PathBuf> {
    Ok(base_dir()?.join("rayust"))
}

/// The folder where every program keeps its settings.
///
/// # Errors
///
/// Fails when neither `XDG_CONFIG_HOME` nor `HOME` is set.
pub fn base_dir() -> Result<PathBuf> {
    // The XDG specification says to ignore a relative path.
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    if let Some(base) = base {
        return Ok(base);
    }
    let home =
        env::home_dir().context("cannot find the home folder; set HOME")?;
    Ok(home.join(".config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_the_defaults() {
        let config = Config::parse("").unwrap();
        assert_eq!(config.theme, "snow");
        assert_eq!(config.idle_seconds, 30);
        assert_eq!(config.mode, Mode::Auto);
        assert_eq!(config.fps, 60);
        assert!(!config.always);
    }

    #[test]
    fn wrong_settings_are_rejected() {
        assert!(Config::parse("idle_seconds = 0").is_err());
        assert!(Config::parse("idle_second = 5").is_err());
        assert!(Config::parse("fps = 0").is_err());
        assert!(Config::parse("mode = \"blue\"").is_err());
    }

    #[test]
    fn a_setting_changes_only_its_line() {
        let text = "# Mine\nfps = 60 # smooth\ntheme = \"snow\"\n";
        assert_eq!(
            replace(text, "fps", "30"),
            "# Mine\nfps = 30\ntheme = \"snow\"\n"
        );
        assert_eq!(
            replace("fps = 60", "always", "true"),
            "fps = 60\nalways = true\n"
        );
        assert_eq!(replace("", "fps", "30"), "fps = 30\n");
    }

    #[test]
    fn values_from_the_command_line_are_checked() {
        assert_eq!(Setting::Always.literal("on").unwrap(), "true");
        assert!(Setting::Always.literal("maybe").is_err());
        assert!(Setting::Fps.literal("fast").is_err());
        assert!(Setting::Mode.literal("blue").is_err());
        assert_eq!(Setting::Mode.literal("light").unwrap(), "\"light\"");
    }

    #[test]
    fn shown_settings_can_be_read_again() {
        let text = "always = true\nmode = \"dark\"\ntheme = 'a\"b'";
        let config = Config::parse(text).unwrap();
        let again = Config::parse(&config.to_string()).unwrap();
        assert!(again.always);
        assert_eq!(again.mode, Mode::Dark);
        assert_eq!(again.theme, "a\"b");
    }
}
