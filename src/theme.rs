// SPDX-License-Identifier: GPL-3.0-or-later

//! Themes: the figures, how they move, and their colors.

use std::fs;
use std::path;

use anyhow::{Context, Result, bail, ensure};
use resvg::tiny_skia::{Pixmap, PremultipliedColorU8, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use serde::Deserialize;

use crate::config;
use crate::desktop::Appearance;

/// Each figure is drawn once in this many sizes, and those are reused.
pub const SIZE_STEPS: usize = 6;

/// More figures than this would cost too much on every frame.
const MAX_COUNT: usize = 500;

/// Opacity of the outline, so that it does not weigh more than the figure.
const OUTLINE_OPACITY: f32 = 0.55;

/// A theme inside the program, so that it works with no files.
struct BuiltIn {
    name: &'static str,
    text: &'static str,
    images: &'static [(&'static str, &'static str)],
}

const BUILT_IN: [BuiltIn; 2] = [
    BuiltIn {
        name: "snow",
        text: include_str!("../themes/snow/theme.toml"),
        images: &[
            ("flake1.svg", include_str!("../themes/snow/flake1.svg")),
            ("flake2.svg", include_str!("../themes/snow/flake2.svg")),
            ("flake3.svg", include_str!("../themes/snow/flake3.svg")),
        ],
    },
    BuiltIn {
        name: "fireflies",
        text: include_str!("../themes/fireflies/theme.toml"),
        images: &[(
            "firefly.svg",
            include_str!("../themes/fireflies/firefly.svg"),
        )],
    },
];

/// The names of every theme: those in the program and the user's.
///
/// # Errors
///
/// Fails when the folder of the user's themes cannot be read.
pub fn names() -> Result<Vec<String>> {
    let mut names: Vec<_> =
        BUILT_IN.iter().map(|theme| theme.name.to_owned()).collect();
    let dir = config::dir()?.join("themes");
    if dir.is_dir() {
        let entries = fs::read_dir(&dir)
            .with_context(|| format!("cannot read {}", dir.display()))?;
        names.extend(
            entries
                .flatten()
                .filter(|entry| entry.path().join("theme.toml").is_file())
                .filter_map(|entry| entry.file_name().into_string().ok()),
        );
    }
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

/// An opaque color: red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// Read `#rrggbb`.
    fn parse(text: &str) -> Result<Self> {
        let value = text
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .with_context(|| {
                format!("wrong color '{text}'; use \"#rrggbb\" or \"accent\"")
            })?;
        let [_, r, g, b] = value.to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

/// The color of a figure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Color {
    /// Those of its image.
    Image,
    /// One for all of it; only the shape of the image is used.
    Flat(Rgb),
}

/// The way figures go.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Path {
    /// From the top to the bottom.
    #[default]
    Fall,
    /// Anywhere, changing direction little by little.
    Float,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    colors: Vec<String>,
    outline: Option<String>,
}

/// A figure ready to draw, in the center of a square image.
pub struct Sprite {
    pub image: Pixmap,
    /// The circle around the center with everything that is not empty. The
    /// sprite stays inside it when it is turned.
    pub radius: f32,
}

/// How many figures there are and how they move.
#[derive(Clone, Debug)]
pub struct Motion {
    pub count: usize,
    pub size: [f32; 2],
    pub path: Path,
    pub speed: [f32; 2],
    pub sway: f32,
    pub spin: f32,
    /// Shortest and longest time from one flash to the next, in seconds.
    pub blink: Option<[f32; 2]>,
}

/// The `theme.toml` file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    images: Vec<String>,
    count: usize,
    size: [f32; 2],
    #[serde(default)]
    path: Path,
    speed: [f32; 2],
    #[serde(default)]
    sway: f32,
    #[serde(default)]
    spin: f32,
    blink: Option<[f32; 2]>,
    dark: Palette,
    light: Palette,
}

/// A theme ready to draw, with its colors already chosen.
pub struct Theme {
    pub motion: Motion,
    images: Vec<Tree>,
    colors: Vec<Color>,
    outline: Option<Rgb>,
}

impl Theme {
    /// Load a theme from the user's folder, or the built-in one.
    ///
    /// # Errors
    ///
    /// Fails when the theme does not exist or has something wrong in it.
    pub fn load(name: &str, appearance: &Appearance) -> Result<Self> {
        ensure!(
            !name.is_empty() && !name.contains('/') && !name.starts_with('.'),
            "wrong theme name '{name}'"
        );
        let themes = config::dir()?.join("themes");
        let dir = themes.join(name);
        let theme = if dir.is_dir() {
            Self::from_dir(&dir, appearance)
        } else if let Some(theme) = BUILT_IN.iter().find(|t| t.name == name) {
            Self::built_in(theme, appearance)
        } else {
            bail!(
                "no theme '{name}'; the program has {}, and yours go in {}",
                BUILT_IN.map(|theme| theme.name).join(" and "),
                themes.display()
            )
        };
        theme.with_context(|| format!("cannot load the theme '{name}'"))
    }

    fn from_dir(dir: &path::Path, appearance: &Appearance) -> Result<Self> {
        let read = |name: &str| {
            let path = dir.join(name);
            fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))
        };
        Self::parse(&read("theme.toml")?, appearance, read)
    }

    fn built_in(theme: &BuiltIn, appearance: &Appearance) -> Result<Self> {
        Self::parse(theme.text, appearance, |name| {
            theme
                .images
                .iter()
                .find(|(image, _)| *image == name)
                .map(|(_, svg)| (*svg).to_owned())
                .with_context(|| format!("no image '{name}'"))
        })
    }

    fn parse(
        text: &str,
        appearance: &Appearance,
        read: impl Fn(&str) -> Result<String>,
    ) -> Result<Self> {
        let file: ThemeFile = toml::from_str(text)?;
        let valid = |[low, high]: [f32; 2], max| {
            low > 0.0 && low <= high && high <= max
        };
        ensure!(
            (1..=MAX_COUNT).contains(&file.count),
            "count must be from 1 to {MAX_COUNT}"
        );
        ensure!(
            valid(file.size, 512.0),
            "size must be [min, max], up to 512"
        );
        ensure!(valid(file.speed, 5000.0), "speed must be [min, max]");
        ensure!(
            file.blink.is_none_or(|blink| valid(blink, 3600.0)),
            "blink must be [min, max] seconds"
        );
        ensure!(
            file.sway.is_finite() && file.spin.is_finite(),
            "sway and spin must be numbers"
        );
        ensure!(!file.images.is_empty(), "images is empty");

        let images = file
            .images
            .iter()
            .map(|name| {
                Tree::from_str(
                    &read(name)?,
                    &Options::default(),
                    &Resolvers::default(),
                )
                .with_context(|| format!("cannot read the image '{name}'"))
            })
            .collect::<Result<_>>()?;

        let palette = if appearance.dark {
            file.dark
        } else {
            file.light
        };
        ensure!(!palette.colors.is_empty(), "colors is empty");
        let color = |text: &String| match text.as_str() {
            // White when the desktop has no accent color.
            "accent" => Ok(appearance.accent.unwrap_or(Rgb([255; 3]))),
            text => Rgb::parse(text),
        };
        Ok(Self {
            motion: Motion {
                count: file.count,
                size: file.size,
                path: file.path,
                speed: file.speed,
                sway: file.sway,
                spin: file.spin,
                blink: file.blink,
            },
            images,
            colors: palette
                .colors
                .iter()
                .map(|text| match text.as_str() {
                    "image" => Ok(Color::Image),
                    _ => color(text).map(Color::Flat),
                })
                .collect::<Result<_>>()?,
            outline: palette.outline.as_ref().map(color).transpose()?,
        })
    }

    /// How many sprites [`Theme::sprites`] returns.
    pub fn sprite_count(&self) -> usize {
        self.images.len() * self.colors.len() * SIZE_STEPS
    }

    /// Draw every figure in every color and size, for one screen scale.
    ///
    /// The size step of a sprite is its index modulo [`SIZE_STEPS`].
    pub fn sprites(&self, scale: f32) -> Vec<Sprite> {
        let [low, high] = self.motion.size;
        let mut sprites = Vec::with_capacity(self.sprite_count());
        for image in &self.images {
            for color in &self.colors {
                for step in 0..SIZE_STEPS {
                    let size = low + (high - low) * step_fraction(step);
                    sprites.push(sprite(
                        image,
                        *color,
                        self.outline,
                        size * scale,
                        scale,
                    ));
                }
            }
        }
        sprites
    }
}

/// Where a size step is between the smallest (0) and the largest (1).
#[allow(clippy::cast_precision_loss)]
pub fn step_fraction(step: usize) -> f32 {
    step as f32 / (SIZE_STEPS - 1) as f32
}

/// Draw one figure in its color, with a thin outline around it.
///
/// The channels are stored as blue,
/// green, red, the order Wayland wants, so that frames need no conversion.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn sprite(
    image: &Tree,
    color: Color,
    outline: Option<Rgb>,
    size: f32,
    outline_width: f32,
) -> Sprite {
    let reach = outline_width.ceil() as i32;
    // One more pixel leaves room to blend the border when it is turned.
    let margin = reach + 1;
    let side = size.ceil() as i32 + 2 * margin;
    let new_pixmap = || {
        Pixmap::new(side as u32, side as u32)
            .expect("the size of a theme is limited when it is loaded")
    };

    let (width, height) = (image.size().width(), image.size().height());
    let zoom = size / width.max(height);
    let center = side as f32 / 2.0;
    let mut shape = new_pixmap();
    resvg::render(
        image,
        Transform::from_scale(zoom, zoom).post_translate(
            center - width * zoom / 2.0,
            center - height * zoom / 2.0,
        ),
        &mut shape.as_mut(),
    );

    let alpha = |x: i32, y: i32| {
        if (0..side).contains(&x) && (0..side).contains(&y) {
            let pixel = shape.pixels()[(y * side + x) as usize];
            f32::from(pixel.alpha()) / 255.0
        } else {
            0.0
        }
    };
    // The outline is the shape grown by its width, with a soft border.
    let grown = |x: i32, y: i32| {
        let mut most = 0.0_f32;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let distance = (dx as f32).hypot(dy as f32);
                let weight = (outline_width + 0.5 - distance).clamp(0.0, 1.0);
                most = most.max(alpha(x + dx, y + dy) * weight);
            }
        }
        most
    };

    let mut result = new_pixmap();
    let mut radius = 0.0_f32;
    for (i, pixel) in result.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as i32 % side, i as i32 / side);
        let fill = alpha(x, y);
        let (edge_color, edge) = match outline {
            Some(rgb) => (rgb, grown(x, y) * OUTLINE_OPACITY * (1.0 - fill)),
            None => (Rgb([0; 3]), 0.0),
        };
        let total = ((fill + edge) * 255.0).round() as u8;
        if total > 0 {
            // Up to the far corner of the pixel.
            let reach = |v: i32| (v as f32 + 0.5 - center).abs() + 0.5;
            radius = radius.max(reach(x).hypot(reach(y)));
        }
        // Already multiplied by the alpha, both of them.
        let own = shape.pixels()[i];
        let own = match color {
            Color::Image => [own.red(), own.green(), own.blue()].map(f32::from),
            Color::Flat(rgb) => rgb.0.map(|c| f32::from(c) * fill),
        };
        let [r, g, b] = [0, 1, 2].map(|c| {
            let value = own[c] + f32::from(edge_color.0[c]) * edge;
            (value.round() as u8).min(total)
        });
        *pixel = PremultipliedColorU8::from_rgba(b, g, r, total)
            .expect("no channel is above the alpha");
    }
    Sprite {
        image: result,
        radius,
    }
}

/// Every theme inside the program, with its name, for the tests.
#[cfg(test)]
pub fn all_built_in(dark: bool) -> Vec<(&'static str, Theme)> {
    let appearance = Appearance {
        dark,
        ..Appearance::default()
    };
    BUILT_IN
        .iter()
        .map(|t| (t.name, Theme::built_in(t, &appearance).unwrap()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appearance(dark: bool) -> Appearance {
        Appearance {
            dark,
            accent: Some(Rgb([1, 2, 3])),
            reduced_motion: false,
        }
    }

    #[test]
    fn colors_follow_the_mode_and_the_accent() {
        let dark = Theme::built_in(&BUILT_IN[0], &appearance(true)).unwrap();
        assert_eq!(dark.colors[0], Color::Flat(Rgb([255; 3])));
        let light = Theme::built_in(&BUILT_IN[0], &appearance(false)).unwrap();
        assert_eq!(light.colors[1], Color::Flat(Rgb([1, 2, 3])));
    }

    #[test]
    fn built_in_themes_are_listed() {
        let names = super::names().unwrap();
        for theme in &BUILT_IN {
            assert!(names.iter().any(|name| name == theme.name));
        }
    }

    #[test]
    fn wrong_colors_are_rejected() {
        assert!(Rgb::parse("#5e81ac").is_ok());
        assert!(Rgb::parse("5e81ac").is_err());
        assert!(Rgb::parse("#fff").is_err());
        assert!(Rgb::parse("#gggggg").is_err());
    }

    /// The names of what is in a folder, sorted.
    fn names(dir: &path::Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn every_theme_and_image_is_in_the_program() {
        let themes = path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        let mut built_in: Vec<_> = BUILT_IN.iter().map(|t| t.name).collect();
        built_in.sort_unstable();
        assert_eq!(names(&themes), built_in);
        for theme in &BUILT_IN {
            let mut files: Vec<_> =
                theme.images.iter().map(|(name, _)| *name).collect();
            files.push("theme.toml");
            files.sort_unstable();
            assert_eq!(names(&themes.join(theme.name)), files);
        }
    }

    #[test]
    fn built_in_themes_are_visible_at_every_size() {
        for dark in [true, false] {
            for (name, theme) in all_built_in(dark) {
                for scale in [1.0, 1.25, 1.5, 2.0] {
                    let sprites = theme.sprites(scale);
                    assert_eq!(sprites.len(), theme.sprite_count());
                    for sprite in sprites {
                        let pixels = sprite.image.pixels();
                        let most = pixels.iter().map(|p| p.alpha()).max();
                        assert!(most > Some(140), "{name} at {scale}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_wrong_theme_is_an_error() {
        let good = BUILT_IN[0].text;
        let parse = |text: &str| {
            Theme::parse(text, &appearance(true), |_| {
                Ok(BUILT_IN[0].images[0].1.to_owned())
            })
        };
        assert!(parse(good).is_ok());
        for (from, to) in [
            ("count = 40", "count = 0"),
            ("count = 40", "count = 501"),
            ("count = 40", "cuont = 40"),
            ("size = [10, 26]", "size = [26, 10]"),
            ("speed = [25, 75]", "speed = [-1, 75]"),
            ("sway = 18", "path = \"up\""),
            ("sway = 18", "blink = [0, 2]"),
            ("\"#ffffff\", ", "\"white\", "),
        ] {
            assert!(good.contains(from), "{from}");
            assert!(parse(&good.replacen(from, to, 1)).is_err(), "{to}");
        }
        let missing =
            Theme::parse(good, &appearance(true), |_| bail!("not found"));
        assert!(missing.is_err());
    }

    #[test]
    fn an_image_can_keep_its_colors() {
        let theme = Theme::built_in(&BUILT_IN[1], &appearance(true)).unwrap();
        let image = &theme.sprites(1.0)[0].image;
        let side = image.width();
        let center = image.pixel(side / 2, side / 2).unwrap();
        // Pale yellow, stored as blue, green, red.
        assert!(center.red() < center.green());
        assert!(center.blue() > 200);
    }

    #[test]
    fn a_theme_name_cannot_leave_its_folder() {
        assert!(Theme::load("../snow", &appearance(true)).is_err());
    }
}
