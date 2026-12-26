// SPDX-License-Identifier: GPL-3.0-or-later

//! What the desktop says: colors, reduced motion and battery.

use std::fs;
use std::path::Path;
use std::time::Duration;

use zbus::{Connection, OwnedVariant, block_on, connection};

use crate::theme::Rgb;

/// The appearance settings of the desktop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub dark: bool,
    pub accent: Option<Rgb>,
    pub reduced_motion: bool,
}

impl Appearance {
    /// Ask the desktop portal, the standard for this on Linux.
    ///
    /// Anything the desktop does not answer keeps its default, so that a
    /// desktop without a portal still works.
    pub fn read() -> Self {
        let connection = connection::Builder::session()
            .method_timeout(Duration::from_secs(1))
            .build();
        let connection = block_on(connection);
        let Ok(connection) = connection else {
            return Self::default();
        };
        let number =
            |key| setting(&connection, key).and_then(|v| u32::try_from(v).ok());
        Self {
            dark: number("color-scheme") == Some(1),
            accent: setting(&connection, "accent-color")
                .and_then(|v| <(f64, f64, f64)>::try_from(v).ok())
                .and_then(accent),
            reduced_motion: number("reduced-motion") == Some(1),
        }
    }
}

fn setting(connection: &Connection, key: &str) -> Option<OwnedVariant> {
    let arguments = ("org.freedesktop.appearance", key);
    let call = connection.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "ReadOne",
        &arguments,
    );
    let reply = block_on(call).ok()?;
    reply.body().deserialize().ok()
}

/// Convert the portal's color; one out of range means "not set".
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn accent((r, g, b): (f64, f64, f64)) -> Option<Rgb> {
    let channels = [r, g, b];
    channels
        .iter()
        .all(|c| (0.0..=1.0).contains(c))
        .then(|| Rgb(channels.map(|c| (c * 255.0).round() as u8)))
}

/// Whether the computer runs on its battery now.
pub fn on_battery() -> bool {
    let Ok(supplies) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    supplies.flatten().any(|s| is_discharging(&s.path()))
}

fn is_discharging(supply: &Path) -> bool {
    let is = |name, value| {
        fs::read_to_string(supply.join(name))
            .is_ok_and(|text| text.trim() == value)
    };
    // The scope tells the laptop's battery from that of a wireless mouse.
    is("type", "Battery")
        && is("status", "Discharging")
        && !is("scope", "Device")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_out_of_range_is_not_set() {
        assert_eq!(accent((1.0, 0.0, 0.5)), Some(Rgb([255, 0, 128])));
        assert_eq!(accent((-1.0, -1.0, -1.0)), None);
    }
}
