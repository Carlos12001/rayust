// SPDX-License-Identifier: GPL-3.0-or-later

//! The transparent layer over one screen, and the figures on it.
//!
//! Each figure is a small surface of its own, which the compositor moves
//! without copying it again. One image as large as the screen would be
//! simpler, but KWin copies all of it on each frame when figures in several
//! places change, and that cost more than everything else together.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use resvg::tiny_skia::{
    FilterQuality, PixmapMut, PixmapPaint, Transform,
};
use smithay_client_toolkit::compositor::{
    CompositorState, FrameCallbackData, Region,
};
use smithay_client_toolkit::reexports::client::QueueHandle;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_output::WlOutput, wl_shm::Format, wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shm::Shm;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1,
    wp_alpha_modifier_v1::WpAlphaModifierV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::app::{App, NoEvents};
use crate::scene::{Placement, Scene};
use crate::theme::{Sprite, Theme};

/// After a pause, such as a suspended computer, go on from the same place.
const MAX_STEP_SECONDS: f32 = 0.1;

/// Degrees a figure turns before it is drawn turned again. The border of a
/// figure moves about one pixel in this much.
const TURN_STEP: f32 = 3.0;

/// Steps from invisible to opaque.
const OPACITY_STEPS: f32 = 32.0;
const OPAQUE: i32 = 32;

/// What is needed to put something on the screen.
pub struct Tools {
    pub compositor: CompositorState,
    pub subcompositor: WlSubcompositor,
    pub viewporter: WpViewporter,
    /// Lets the compositor change the opacity. Without it, a figure is drawn
    /// again for each step.
    pub alpha: Option<WpAlphaModifierV1>,
    pub shm: Shm,
}

/// What a figure looks like, apart from where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    /// The angle, in units of [`TURN_STEP`].
    turn: i32,
    /// From 0 to [`OPACITY_STEPS`].
    opacity: i32,
}

/// The sizes of the image of a figure, in pixels of the screen, and of its
/// surface, in the units of the compositor.
///
/// A surface can only be placed at whole units, which are larger than a pixel
/// when the screen has a scale. To place it at any pixel, the image is larger
/// than the surface, which shows a different part of it each time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sizes {
    image: i32,
    surface: i32,
}

/// Where the surface of a figure goes, and the part of its image it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Position {
    x: i32,
    y: i32,
    crop_x: f32,
    crop_y: f32,
}

/// One figure on the screen.
struct Flake {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    alpha: Option<WpAlphaModifierSurfaceV1>,
    sizes: Sizes,
    /// Two, because the compositor may still be reading the last one.
    buffers: [Buffer; 2],
    /// How it was last drawn.
    look: Option<Look>,
    /// How it was last asked to look, also when the compositor does a part.
    asked: Option<Look>,
    position: Option<Position>,
}

/// What depends on the scale of the screen.
struct Canvas {
    flakes: Vec<Flake>,
    sprites: Vec<Sprite>,
    pool: SlotPool,
    /// One empty pixel: the layer has to show something to be on the screen.
    _blank: Buffer,
}

/// The layer over one screen.
pub struct Overlay {
    pub output: WlOutput,
    // Before the layer, so that the figures go before what they are on.
    canvas: Option<Canvas>,
    layer: LayerSurface,
    viewport: WpViewport,
    fractional: WpFractionalScaleV1,
    /// Size before the scale is applied; unknown until the first configure.
    size: Option<(u32, u32)>,
    scale: f32,
    scene: Option<Scene>,
    last_draw: Option<Instant>,
    /// When the next frame should be drawn; unknown before the first one.
    pub due: Option<Instant>,
}

impl Overlay {
    pub fn new(
        output: WlOutput,
        layer: LayerSurface,
        viewport: WpViewport,
        fractional: WpFractionalScaleV1,
    ) -> Self {
        Self {
            output,
            canvas: None,
            layer,
            viewport,
            fractional,
            size: None,
            scale: 1.0,
            scene: None,
            last_draw: None,
            due: None,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        self.layer.wl_surface()
    }

    /// Take the size the compositor gives.
    pub fn set_size(&mut self, size: (u32, u32)) {
        if self.size != Some(size) {
            self.size = Some(size);
            self.canvas = None;
            self.scene = None;
        }
    }

    /// Take the scale of the screen; the next frame uses it.
    #[allow(clippy::float_cmp)]
    pub fn set_scale(&mut self, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            self.canvas = None;
        }
    }

    /// Set when the frame after this one is due.
    ///
    /// It counts from when this one was due, not from now. The average is
    /// then right even when the screen's rate is not a multiple of it.
    pub fn schedule(&mut self, frame_time: Duration) {
        let now = Instant::now();
        let next = self.due.map_or(now, |due| due + frame_time);
        // After a pause, do not hurry to draw the frames that were missed.
        self.due = Some(next.max(now));
    }

    /// Draw the next frame and ask to be told when it is time for another.
    ///
    /// # Errors
    ///
    /// Fails when there is no memory for the figures.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )]
    pub fn draw(
        &mut self,
        qh: &QueueHandle<App>,
        tools: &Tools,
        theme: &Theme,
        opacity: f32,
    ) -> Result<()> {
        let Some((width, height)) = self.size else {
            return Ok(());
        };
        let now = Instant::now();
        let seconds = self
            .last_draw
            .map_or(0.0, |last| (now - last).as_secs_f32());
        self.last_draw = Some(now);

        let scene = self.scene.get_or_insert_with(|| {
            Scene::new(
                &theme.motion,
                theme.sprite_count(),
                width as f32,
                height as f32,
            )
        });
        scene.advance(seconds.min(MAX_STEP_SECONDS));

        let surface = self.layer.wl_surface();
        let canvas = match &mut self.canvas {
            Some(canvas) => canvas,
            empty => {
                self.viewport.set_destination(width as i32, height as i32);
                let canvas =
                    Canvas::new(qh, tools, theme, scene, surface, self.scale)?;
                empty.insert(canvas)
            }
        };
        for (flake, placement) in
            canvas.flakes.iter_mut().zip(scene.placements())
        {
            let sprite = &canvas.sprites[placement.sprite];
            let look = Look {
                turn: (placement.angle / TURN_STEP).round() as i32,
                opacity: (opacity * placement.opacity * OPACITY_STEPS).round()
                    as i32,
            };
            flake.update(
                &mut canvas.pool,
                sprite,
                look,
                &placement,
                self.scale,
            );
        }
        surface.frame(qh, FrameCallbackData(surface.clone()));
        // The changes of every figure are shown with this commit, together.
        self.layer.commit();
        Ok(())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        // These must go before the surface, which goes with the layer.
        self.canvas = None;
        self.viewport.destroy();
        self.fractional.destroy();
    }
}

impl Canvas {
    fn new(
        qh: &QueueHandle<App>,
        tools: &Tools,
        theme: &Theme,
        scene: &Scene,
        parent: &WlSurface,
        scale: f32,
    ) -> Result<Self> {
        // It grows as the figures are added.
        let mut pool = SlotPool::new(4096, &tools.shm)
            .context("cannot get memory for the figures")?;
        let (blank, _) = pool
            .create_buffer(1, 1, 4, Format::Argb8888)
            .context("cannot create the layer")?;
        blank.attach_to(parent).context("cannot attach")?;
        parent.damage_buffer(0, 0, 1, 1);

        let sprites = theme.sprites(scale);
        let flakes = scene
            .placements()
            .map(|placement| {
                let sizes = Sizes::new(sprites[placement.sprite].radius, scale);
                Flake::new(qh, tools, parent, &mut pool, sizes)
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            flakes,
            sprites,
            pool,
            _blank: blank,
        })
    }
}

impl Sizes {
    /// Make room for a figure of this radius, in pixels, at any crop.
    #[allow(clippy::cast_possible_truncation)]
    fn new(radius: f32, scale: f32) -> Self {
        // Two more pixels, for the blending between pixels and the rounding.
        let radius = radius + 2.0;
        let half = (radius + 2.0 * scale).ceil();
        Self {
            image: half as i32 * 2,
            surface: ((half + radius) / scale).ceil() as i32,
        }
    }
}

impl Position {
    /// Put the center of a figure at the nearest pixel of the screen.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn new(placement: &Placement, sizes: Sizes, scale: f32) -> Self {
        let half = sizes.image as f32 / 2.0;
        let along = |center: f32| {
            let start = (center * scale).round() - half;
            let unit = (start / scale).ceil();
            (unit as i32, (unit * scale - start).max(0.0))
        };
        let (x, crop_x) = along(placement.x);
        let (y, crop_y) = along(placement.y);
        Self {
            x,
            y,
            crop_x,
            crop_y,
        }
    }
}

impl Flake {
    fn new(
        qh: &QueueHandle<App>,
        tools: &Tools,
        parent: &WlSurface,
        pool: &mut SlotPool,
        sizes: Sizes,
    ) -> Result<Self> {
        // A surface takes every click by default; an empty region, none.
        let region = Region::new(&tools.compositor)?;
        let mut buffer = || {
            pool.create_buffer(
                sizes.image,
                sizes.image,
                sizes.image * 4,
                Format::Argb8888,
            )
            .map(|(buffer, _)| buffer)
            .context("cannot create a figure")
        };
        let buffers = [buffer()?, buffer()?];

        let compositor = tools.compositor.wl_compositor();
        let surface = compositor.create_surface(qh, NoEvents);
        surface.set_input_region(Some(region.wl_region()));
        let viewport = tools.viewporter.get_viewport(&surface, qh, NoEvents);
        viewport.set_destination(sizes.surface, sizes.surface);
        let alpha = tools
            .alpha
            .as_ref()
            .map(|alpha| alpha.get_surface(&surface, qh, NoEvents));
        let subsurface = tools
            .subcompositor
            .get_subsurface(&surface, parent, qh, NoEvents);
        Ok(Self {
            surface,
            subsurface,
            viewport,
            alpha,
            sizes,
            buffers,
            look: None,
            asked: None,
            position: None,
        })
    }

    /// Send to the compositor what changed in the figure, if anything.
    fn update(
        &mut self,
        pool: &mut SlotPool,
        sprite: &Sprite,
        look: Look,
        placement: &Placement,
        scale: f32,
    ) {
        let asked = self.asked.replace(look);
        if look.opacity == 0 && asked.is_some_and(|l| l.opacity == 0) {
            // Nobody sees where it goes, so the compositor need not know.
            return;
        }
        let mut look = look;
        let mut new_alpha = false;
        if let Some(alpha) = &self.alpha {
            new_alpha = asked.map(|l| l.opacity) != Some(look.opacity);
            if new_alpha {
                alpha.set_multiplier(multiplier(look.opacity));
            }
            look.opacity = OPAQUE;
        }
        let new_look =
            self.look != Some(look) && self.paint(pool, sprite, look).is_some();
        if new_look {
            self.look = Some(look);
        }

        let position = Position::new(placement, self.sizes, scale);
        let old = self.position.replace(position);
        if old.map(|p| (p.x, p.y)) != Some((position.x, position.y)) {
            self.subsurface.set_position(position.x, position.y);
        }
        let new_crop = old.map(|p| (p.crop_x, p.crop_y))
            != Some((position.crop_x, position.crop_y));
        if new_crop {
            #[allow(clippy::cast_precision_loss)]
            let shown = f64::from(self.sizes.surface as f32 * scale);
            self.viewport.set_source(
                position.crop_x.into(),
                position.crop_y.into(),
                shown,
                shown,
            );
        }
        if new_look || new_alpha || new_crop {
            self.surface.commit();
        }
    }

    /// Draw the figure in a buffer and attach it.
    ///
    /// Returns `None` when the compositor is using both buffers. The figure
    /// then stays as it was until the next frame.
    #[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
    fn paint(
        &self,
        pool: &mut SlotPool,
        sprite: &Sprite,
        look: Look,
    ) -> Option<()> {
        let side = self.sizes.image;
        let buffer = self
            .buffers
            .iter()
            .find(|buffer| !buffer.slot().has_active_buffers())?;
        let pixels = buffer.canvas(pool)?;
        turn(pixels, side as u32, sprite, look)?;
        buffer.attach_to(&self.surface).ok()?;
        self.surface.damage_buffer(0, 0, side, side);
        Some(())
    }
}

impl Drop for Flake {
    fn drop(&mut self) {
        if let Some(alpha) = &self.alpha {
            alpha.destroy();
        }
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

/// An opacity the way the protocol wants it: the whole range of a `u32`.
fn multiplier(opacity: i32) -> u32 {
    let step = u32::MAX / OPAQUE.unsigned_abs();
    if opacity >= OPAQUE {
        u32::MAX
    } else {
        opacity.max(0).unsigned_abs() * step
    }
}

/// Draw a sprite, turned, in the center of a square image.
#[allow(clippy::cast_precision_loss)]
fn turn(
    pixels: &mut [u8],
    side: u32,
    sprite: &Sprite,
    look: Look,
) -> Option<()> {
    pixels.fill(0);
    let center = side as f32 / 2.0;
    let half = sprite.image.width() as f32 / 2.0;
    let paint = PixmapPaint {
        opacity: look.opacity as f32 / OPACITY_STEPS,
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    PixmapMut::from_bytes(pixels, side, side)?.draw_pixmap(
        0,
        0,
        sprite.image.as_ref(),
        &paint,
        Transform::from_translate(-half, -half)
            .post_rotate(look.turn as f32 * TURN_STEP)
            .post_translate(center, center),
        None,
    );
    Some(())
}

#[cfg(test)]
#[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
mod tests {
    use resvg::tiny_skia::Pixmap;

    use super::*;

    const SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.7, 3.0];

    fn square() -> Sprite {
        let mut image = Pixmap::new(20, 20).unwrap();
        image.data_mut().fill(255);
        Sprite {
            image,
            radius: 10.0 * std::f32::consts::SQRT_2,
        }
    }

    #[test]
    fn a_figure_is_at_its_pixel_and_never_cut() {
        for scale in SCALES {
            let radius = 21.3;
            let sizes = Sizes::new(radius, scale);
            let image = sizes.image as f32;
            let shown = sizes.surface as f32 * scale;
            for i in -200..2000 {
                let center = i as f32 * 0.37;
                let placement = Placement {
                    sprite: 0,
                    x: center,
                    y: 0.0,
                    angle: 0.0,
                    opacity: 1.0,
                };
                let at = Position::new(&placement, sizes, scale);

                let pixel = at.x as f32 * scale + image / 2.0 - at.crop_x;
                assert!((pixel - (center * scale).round()).abs() < 0.01);
                // Asking for a part outside the image is a fatal error.
                assert!(at.crop_x >= 0.0 && at.crop_x + shown < image);
                assert!(at.crop_x <= image / 2.0 - radius);
                assert!(at.crop_x + shown >= image / 2.0 + radius);
            }
        }
    }

    /// Check that nothing reaches the border of the image at any turn.
    fn assert_not_cut(sprite: &Sprite, scale: f32, name: &str) {
        let side = Sizes::new(sprite.radius, scale).image as u32;
        for turns in (0..120).step_by(7) {
            let mut image = Pixmap::new(side, side).unwrap();
            let look = Look {
                turn: turns,
                opacity: OPAQUE,
            };
            turn(image.data_mut(), side, sprite, look).unwrap();
            assert!(image.data().iter().any(|byte| *byte > 0), "{name}");
            for i in 0..side {
                let last = side - 1;
                for (x, y) in [(i, 0), (0, i), (i, last), (last, i)] {
                    let alpha = image.pixel(x, y).unwrap().alpha();
                    assert_eq!(alpha, 0, "{name}");
                }
            }
        }
    }

    #[test]
    fn turning_does_not_cut_a_figure() {
        for scale in SCALES {
            assert_not_cut(&square(), scale, "square");
            for (name, theme) in crate::theme::all_built_in(true) {
                for sprite in theme.sprites(scale) {
                    assert_not_cut(&sprite, scale, name);
                }
            }
        }
    }

    #[test]
    fn the_opacity_covers_the_whole_range() {
        assert_eq!(multiplier(0), 0);
        assert_eq!(multiplier(OPAQUE), u32::MAX);
        assert!(multiplier(16).abs_diff(u32::MAX / 2) < 64);
    }

    #[test]
    fn opacity_fades_a_figure() {
        let most = |opacity| {
            let mut image = Pixmap::new(40, 40).unwrap();
            let look = Look { turn: 0, opacity };
            turn(image.data_mut(), 40, &square(), look).unwrap();
            image.data().iter().copied().max().unwrap()
        };
        assert_eq!(most(0), 0);
        assert!((126..=129).contains(&most(16)));
        assert_eq!(most(32), 255);
    }
}
