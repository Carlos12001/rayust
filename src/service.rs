// SPDX-License-Identifier: GPL-3.0-or-later

//! The systemd user service that runs the program in the background.

use std::io::ErrorKind;
use std::process::{Command, Stdio};
use std::{env, fs};

use anyhow::{Context, Result, ensure};

use crate::config;

const UNIT: &str = "rayust.service";

/// Start the program now, in the background.
///
/// # Errors
///
/// Fails when the service file cannot be written or systemd refuses it.
pub fn turn_on() -> Result<()> {
    write_unit()?;
    systemctl(&["start", UNIT])
}

/// Stop the program now, leaving nothing running.
///
/// # Errors
///
/// Fails when systemd cannot stop the service.
pub fn turn_off() -> Result<()> {
    // Before the first time it is turned on there is nothing to stop.
    if unit_path()?.exists() {
        systemctl(&["stop", UNIT])?;
    }
    Ok(())
}

/// Choose whether the program starts with the session.
///
/// This does not start or stop it now.
///
/// # Errors
///
/// Fails when the service file cannot be written or systemd refuses it.
pub fn set_startup(startup: bool) -> Result<()> {
    if startup {
        write_unit()?;
        systemctl(&["enable", UNIT])
    } else if unit_path()?.exists() {
        systemctl(&["disable", UNIT])
    } else {
        Ok(())
    }
}

/// Whether the program is running as a service.
///
/// # Errors
///
/// Fails when `systemctl` cannot be run.
pub fn is_on() -> Result<bool> {
    ask("is-active")
}

/// Whether the program starts with the session.
///
/// # Errors
///
/// Fails when `systemctl` cannot be run.
pub fn is_startup() -> Result<bool> {
    ask("is-enabled")
}

/// Ask systemd something about the service that it answers with yes or no.
fn ask(question: &str) -> Result<bool> {
    let status = Command::new("systemctl")
        .args(["--user", "--quiet", question, UNIT])
        .stderr(Stdio::null())
        .status()
        .context("cannot run systemctl")?;
    Ok(status.success())
}

/// Start the service again if it is running, to read new settings.
///
/// # Errors
///
/// Fails when systemd cannot start it again.
pub fn reload() -> Result<()> {
    systemctl(&["try-restart", UNIT])
}

fn unit_path() -> Result<std::path::PathBuf> {
    Ok(config::base_dir()?.join("systemd/user").join(UNIT))
}

/// Write the service file, unless it is already right.
fn write_unit() -> Result<()> {
    let program = env::current_exe().context("cannot find this program")?;
    let program = program
        .to_str()
        .context("the path of this program is not valid UTF-8")?;
    let text = unit(program);
    let path = unit_path()?;
    match fs::read_to_string(&path) {
        Ok(old) if old == text => return Ok(()),
        Err(e) if e.kind() != ErrorKind::NotFound => {
            return Err(e)
                .with_context(|| format!("cannot read {}", path.display()));
        }
        _ => {}
    }
    config::write(&path, &text)?;
    systemctl(&["daemon-reload"])
}

/// The text of the service file.
///
/// Each new setting starts the service again, and systemd would refuse after
/// a few in a row, so its limit is off. The pause between restarts is enough
/// to keep a failure from using the processor.
fn unit(program: &str) -> String {
    // In a service file these characters have a meaning of their own.
    let program = program
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    format!(
        "# Written by rayust; a change here is lost.\n\
         [Unit]\n\
         Description=Animations over the windows while you are away\n\
         PartOf=graphical-session.target\n\
         After=graphical-session.target\n\
         StartLimitIntervalSec=0\n\
         \n\
         [Service]\n\
         ExecStart=\"{program}\" run\n\
         Restart=on-failure\n\
         RestartSec=10\n\
         \n\
         [Install]\n\
         WantedBy=graphical-session.target\n"
    )
}

fn systemctl(arguments: &[&str]) -> Result<()> {
    let output = Command::new("systemctl")
        .args(["--user", "--quiet"])
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .context("cannot run systemctl")?;
    ensure!(
        output.status.success(),
        "systemctl {} failed: {}",
        arguments.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_characters_in_the_path_are_escaped() {
        let text = unit("/home/a b/100%/$x/rayust");
        assert!(
            text.contains("ExecStart=\"/home/a b/100%%/$$x/rayust\" run\n")
        );
    }
}
