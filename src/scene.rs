// SPDX-License-Identifier: GPL-3.0-or-later

//! The moving figures of one screen.

use std::f32::consts::TAU;

use crate::theme::{Motion, Path, SIZE_STEPS, step_fraction};

/// The fastest a floating figure changes direction, in radians per second.
const WANDER: f32 = 0.9;

/// The parts of the time between two flashes when the light grows, and when
/// it has gone out again. It is dark for the rest.
const BRIGHTEST: f32 = 0.12;
const DARK: f32 = 0.6;

/// One figure. Positions are in pixels, before the scale of the screen.
struct Figure {
    sprite: usize,
    x: f32,
    y: f32,
    speed: f32,
    sway: f32,
    /// Where it is in its drift to the sides, in radians.
    phase: f32,
    /// How fast it drifts, in radians per second.
    rate: f32,
    angle: f32,
    spin: f32,
    /// Where a floating figure goes, in radians.
    heading: f32,
    blink: Option<Blink>,
}

/// The light of a figure that goes on and off.
struct Blink {
    /// Seconds from one flash to the next.
    period: f32,
    /// How much of that time has passed, from 0 to 1.
    time: f32,
}

impl Blink {
    /// How bright it is, from 0 to 1: it lights up fast and fades slowly.
    fn light(&self) -> f32 {
        if self.time < BRIGHTEST {
            self.time / BRIGHTEST
        } else {
            let left = (DARK - self.time) / (DARK - BRIGHTEST);
            left.max(0.0).powi(2)
        }
    }
}

/// Where to draw a sprite now.
pub struct Placement {
    pub sprite: usize,
    pub x: f32,
    pub y: f32,
    /// In degrees.
    pub angle: f32,
    /// From 0 to 1.
    pub opacity: f32,
}

/// All the figures of one screen.
pub struct Scene {
    width: f32,
    height: f32,
    /// How far outside the screen a figure is no longer visible.
    margin: f32,
    path: Path,
    figures: Vec<Figure>,
}

fn between(low: f32, high: f32) -> f32 {
    low + (high - low) * fastrand::f32()
}

/// Bring back by the opposite side what has left the screen by one.
fn around(position: f32, length: f32, margin: f32) -> f32 {
    (position + margin).rem_euclid(length + 2.0 * margin) - margin
}

impl Scene {
    /// Spread the figures over a screen of this size.
    pub fn new(
        motion: &Motion,
        sprite_count: usize,
        width: f32,
        height: f32,
    ) -> Self {
        let [slow, fast] = motion.speed;
        let margin = motion.size[1];
        let figures = (0..motion.count)
            .map(|_| {
                let sprite = fastrand::usize(..sprite_count);
                // The large ones look closer, so they fall faster.
                let near = step_fraction(sprite % SIZE_STEPS);
                let pace = near * 0.7 + fastrand::f32() * 0.3;
                Figure {
                    sprite,
                    x: between(0.0, width),
                    y: between(-margin, height + margin),
                    speed: slow + (fast - slow) * pace,
                    sway: motion.sway * between(0.4, 1.0),
                    phase: between(0.0, TAU),
                    rate: between(0.4, 1.1),
                    angle: between(0.0, 360.0),
                    spin: between(-motion.spin, motion.spin),
                    heading: between(0.0, TAU),
                    blink: motion.blink.map(|[short, long]| Blink {
                        period: between(short, long),
                        time: fastrand::f32(),
                    }),
                }
            })
            .collect();
        Self {
            width,
            height,
            margin,
            path: motion.path,
            figures,
        }
    }

    /// Move every figure forward by this many seconds.
    pub fn advance(&mut self, seconds: f32) {
        for figure in &mut self.figures {
            figure.phase = (figure.phase + figure.rate * seconds) % TAU;
            figure.angle = (figure.angle + figure.spin * seconds) % 360.0;
            if let Some(blink) = &mut figure.blink {
                blink.time = (blink.time + seconds / blink.period) % 1.0;
            }
            let step = figure.speed * seconds;
            match self.path {
                Path::Fall => {
                    figure.y += step;
                    if figure.y > self.height + self.margin {
                        figure.y = -self.margin;
                        figure.x = between(0.0, self.width);
                    }
                }
                Path::Float => {
                    figure.heading += WANDER * figure.phase.sin() * seconds;
                    let (sin, cos) = figure.heading.sin_cos();
                    figure.x =
                        around(figure.x + step * cos, self.width, self.margin);
                    figure.y =
                        around(figure.y + step * sin, self.height, self.margin);
                }
            }
        }
    }

    /// Where each figure is now.
    pub fn placements(&self) -> impl Iterator<Item = Placement> {
        self.figures.iter().map(|figure| Placement {
            sprite: figure.sprite,
            x: figure.x + figure.sway * figure.phase.sin(),
            y: figure.y,
            angle: figure.angle,
            opacity: figure.blink.as_ref().map_or(1.0, Blink::light),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(path: Path) -> Scene {
        let motion = Motion {
            count: 50,
            size: [10.0, 20.0],
            path,
            speed: [100.0, 200.0],
            sway: 5.0,
            spin: 10.0,
            blink: Some([1.0, 2.0]),
        };
        Scene::new(&motion, SIZE_STEPS, 300.0, 200.0)
    }

    #[test]
    fn falling_figures_come_back_from_the_top() {
        let mut scene = scene(Path::Fall);
        for _ in 0..1000 {
            scene.advance(0.033);
            assert!(scene.placements().all(|p| {
                (-20.0..=220.0).contains(&p.y) && (-5.0..=305.0).contains(&p.x)
            }));
        }
    }

    #[test]
    fn floating_figures_stay_around_the_screen() {
        let mut scene = scene(Path::Float);
        for _ in 0..1000 {
            scene.advance(0.033);
            assert!(scene.placements().all(|p| {
                (-20.0..=220.0).contains(&p.y) && (-25.0..=325.0).contains(&p.x)
            }));
        }
    }

    #[test]
    fn built_in_themes_work_for_ten_minutes() {
        const STEP: f32 = 1.0 / 30.0;
        let (width, height) = (1280.0, 720.0);
        for (name, theme) in crate::theme::all_built_in(true) {
            let motion = &theme.motion;
            let mut scene =
                Scene::new(motion, theme.sprite_count(), width, height);
            let edge = motion.size[1] + motion.sway.abs() + 0.1;
            let (mut darkest, mut brightest) = (1.0_f32, 0.0_f32);
            for _ in 0..600 * 30 {
                scene.advance(STEP);
                for p in scene.placements() {
                    assert!((-edge..=width + edge).contains(&p.x), "{name}");
                    assert!((-edge..=height + edge).contains(&p.y), "{name}");
                    darkest = darkest.min(p.opacity);
                    brightest = brightest.max(p.opacity);
                }
            }
            assert!(brightest > 0.95, "{name}");
            assert_eq!(darkest < 0.01, motion.blink.is_some(), "{name}");
        }
    }

    #[test]
    fn a_light_goes_on_and_off() {
        let light = |time| Blink { period: 1.0, time }.light();
        assert!(light(0.0).abs() < 0.001);
        assert!((light(BRIGHTEST) - 1.0).abs() < 0.001);
        assert!(light(DARK).abs() < 0.001);
        assert!(light(0.9).abs() < 0.001);
    }
}
