// SPDX-License-Identifier: GPL-3.0-or-later

//! The connection to the desktop: when to show the layers, and when not.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use smithay_client_toolkit::compositor::{
    CompositorHandler, CompositorState, Region,
};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_output::{Transform, WlOutput},
    wl_seat::WlSeat,
    wl_surface::WlSurface,
};
use smithay_client_toolkit::reexports::client::{
    Connection, Proxy, QueueHandle,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler,
    LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_registry, registry_handlers};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};

use crate::config::{Config, Mode};
use crate::desktop::{self, Appearance};
use crate::overlay::{Overlay, Tools};
use crate::theme::Theme;
use crate::{ERROR, WARNING};

/// A frame may be drawn this much before it is due, or small delays of the
/// screen would make it miss a refresh.
const EARLY: Duration = Duration::from_millis(1);

/// How often to look at the desktop when the theme is shown all the time.
const REVIEW: Duration = Duration::from_secs(60);

const FADE_IN: Duration = Duration::from_millis(1500);
const FADE_OUT: Duration = Duration::from_millis(400);

/// When to show the theme.
#[derive(Clone, Copy)]
pub enum Trigger {
    /// Each time there is no input for this long.
    Idle(Duration),
    /// All the time.
    Always,
    /// At once, for this long, and then exit.
    Now(Duration),
}

/// What is on the screens.
struct Show {
    appearance: Appearance,
    theme: Theme,
    overlays: Vec<Overlay>,
    started: Instant,
    ending: Option<Instant>,
}

impl Show {
    fn opacity(&self) -> f32 {
        let part = |since: Instant, total: Duration| {
            (since.elapsed().as_secs_f32() / total.as_secs_f32()).min(1.0)
        };
        let shown = part(self.started, FADE_IN);
        shown * self.ending.map_or(1.0, |end| 1.0 - part(end, FADE_OUT))
    }
}

/// The state of the program.
pub struct App {
    registry: RegistryState,
    outputs: OutputState,
    layer_shell: LayerShell,
    tools: Tools,
    scales: WpFractionalScaleManagerV1,
    events: LoopHandle<'static, App>,
    config: Config,
    show: Option<Show>,
    exit: bool,
}

/// Show the theme when the trigger says so.
///
/// # Errors
///
/// Fails when the theme is wrong, when the desktop lacks something the
/// program needs, or when the connection to it is lost.
pub fn run(config: Config, trigger: Trigger) -> Result<()> {
    // A wrong theme is reported now, not the first time you are away.
    Theme::load(&config.theme, &Appearance::default())?;

    let connection = Connection::connect_to_env()
        .context("cannot connect to a Wayland session")?;
    let (globals, queue) = registry_queue_init::<App>(&connection)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<'static, App> = EventLoop::try_new()?;
    let needs = |what: &str| format!("this desktop does not support {what}");

    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        layer_shell: LayerShell::bind(&globals, &qh)
            .with_context(|| needs("layers (wlr-layer-shell)"))?,
        tools: Tools {
            compositor: CompositorState::bind(&globals, &qh)
                .with_context(|| needs("wl_compositor"))?,
            subcompositor: globals
                .bind(&qh, 1..=1, NoEvents)
                .with_context(|| needs("wl_subcompositor"))?,
            viewporter: globals
                .bind(&qh, 1..=1, NoEvents)
                .with_context(|| needs("wp_viewporter"))?,
            alpha: globals.bind(&qh, 1..=1, NoEvents).ok(),
            shm: Shm::bind(&globals, &qh).with_context(|| needs("wl_shm"))?,
        },
        scales: globals
            .bind(&qh, 1..=1, NoEvents)
            .with_context(|| needs("wp_fractional_scale_v1"))?,
        events: event_loop.handle(),
        config,
        show: None,
        exit: false,
    };

    // Kept until the end: the desktop stops telling when they are dropped.
    let _idle = if let Trigger::Idle(after) = trigger {
        let notifier: ExtIdleNotifierV1 = globals
            .bind(&qh, 1..=1, NoEvents)
            .with_context(|| needs("ext_idle_notifier_v1"))?;
        let seat: WlSeat = globals
            .bind(&qh, 1..=1, NoEvents)
            .with_context(|| needs("wl_seat"))?;
        let timeout = u32::try_from(after.as_millis())?;
        // This request, unlike get_input_idle_notification, respects the
        // programs that ask to keep the screen on, such as video players.
        let notification =
            notifier.get_idle_notification(timeout, &seat, &qh, IdleEvents);
        Some((notifier, seat, notification))
    } else {
        None
    };

    WaylandSource::new(connection, queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow!("cannot wait for the desktop: {e}"))?;

    // The list of screens arrives with the first events.
    let soon = Duration::from_millis(100);
    if let Trigger::Always = trigger {
        event_loop
            .handle()
            .insert_source(Timer::from_duration(soon), move |_, (), app| {
                app.review(&qh);
                TimeoutAction::ToDuration(REVIEW)
            })
            .map_err(|e| anyhow!("cannot start a timer: {e}"))?;
    } else if let Trigger::Now(length) = trigger {
        app.after(soon, move |app| {
            let appearance = app.appearance();
            app.start(&qh, appearance);
        })?;
        app.after(length, App::stop)?;
        app.after(length + FADE_OUT, |app| app.exit = true)?;
    }

    while !app.exit {
        event_loop
            .dispatch(None, &mut app)
            .context("lost the connection to the desktop")?;
    }
    Ok(())
}

impl App {
    /// Call a function once, after some time.
    fn after(
        &self,
        delay: Duration,
        call: impl FnOnce(&mut Self) + 'static,
    ) -> Result<()> {
        let mut call = Some(call);
        self.events
            .insert_source(Timer::from_duration(delay), move |_, (), app| {
                if let Some(call) = call.take() {
                    call(app);
                }
                TimeoutAction::Drop
            })
            .map_err(|e| anyhow!("cannot start a timer: {e}"))?;
        Ok(())
    }

    /// What the desktop says, with the mode of the settings.
    fn appearance(&self) -> Appearance {
        let mut appearance = Appearance::read();
        match self.config.mode {
            Mode::Auto => {}
            Mode::Dark => appearance.dark = true,
            Mode::Light => appearance.dark = false,
        }
        appearance
    }

    /// Whether the battery setting lets the theme be shown now.
    fn has_power(&self) -> bool {
        self.config.on_battery || !desktop::on_battery()
    }

    /// You are away: show the theme, unless a setting says not to.
    fn on_idle(&mut self, qh: &QueueHandle<Self>) {
        if self.has_power() {
            let appearance = self.appearance();
            self.start(qh, appearance);
        }
    }

    /// Keep the theme on the screen, and follow what changes meanwhile.
    fn review(&mut self, qh: &QueueHandle<Self>) {
        let appearance = self.appearance();
        if !self.has_power() || appearance.reduced_motion {
            self.stop();
        } else if self
            .show
            .as_ref()
            .is_none_or(|show| show.appearance != appearance)
        {
            self.start(qh, appearance);
        }
    }

    fn start(&mut self, qh: &QueueHandle<Self>, appearance: Appearance) {
        if appearance.reduced_motion {
            anstream::eprintln!(
                "rayust: {WARNING}warning:{WARNING:#} nothing to show, the desktop asks \
                 for reduced motion"
            );
            return;
        }
        match Theme::load(&self.config.theme, &appearance) {
            Ok(theme) => {
                self.show = Some(Show {
                    appearance,
                    theme,
                    overlays: Vec::new(),
                    started: Instant::now(),
                    ending: None,
                });
                for output in self.outputs.outputs().collect::<Vec<_>>() {
                    self.cover(qh, output);
                }
            }
            Err(error) => {
                anstream::eprintln!("rayust: {ERROR}error:{ERROR:#} {error:#}")
            }
        }
    }

    /// You are back: fade out, and then free everything.
    fn stop(&mut self) {
        let Some(show) = &mut self.show else {
            return;
        };
        let ending = Instant::now();
        show.ending = Some(ending);
        // Not left to the last frame: a screen that is off asks for none.
        let end = self.after(FADE_OUT, move |app| {
            if app.show.as_ref().is_some_and(|s| s.ending == Some(ending)) {
                app.show = None;
            }
        });
        if end.is_err() {
            self.show = None;
        }
    }

    /// Put a layer over a screen, if the theme is being shown.
    fn cover(&mut self, qh: &QueueHandle<Self>, output: WlOutput) {
        let Some(show) = &mut self.show else {
            return;
        };
        if show.overlays.iter().any(|o| o.output == output) {
            return;
        }
        let surface = self.tools.compositor.create_surface(qh);
        let viewport =
            self.tools.viewporter.get_viewport(&surface, qh, NoEvents);
        let fractional = self.scales.get_fractional_scale(
            &surface,
            qh,
            ScaleEvents(surface.clone()),
        );
        // Top, not Overlay: a window in full screen stays above it.
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Top,
            Some("rayust"),
            Some(&output),
        );
        layer.set_anchor(Anchor::all());
        // Cover the panels too, instead of the space they leave.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // An empty region, so that clicks go to the windows below.
        match Region::new(&self.tools.compositor) {
            Ok(region) => layer.set_input_region(Some(region.wl_region())),
            Err(error) => {
                // Without it the layer would take every click.
                anstream::eprintln!("rayust: {ERROR}error:{ERROR:#} {error}");
                return;
            }
        }
        layer.commit();
        show.overlays
            .push(Overlay::new(output, layer, viewport, fractional));
    }

    fn overlay(&mut self, surface: &WlSurface) -> Option<&mut Overlay> {
        self.show
            .as_mut()?
            .overlays
            .iter_mut()
            .find(|overlay| overlay.surface() == surface)
    }

    fn draw(&mut self, qh: &QueueHandle<Self>, surface: &WlSurface) {
        let Some(show) = &mut self.show else {
            return;
        };
        let opacity = show.opacity();
        let Some(index) =
            show.overlays.iter().position(|o| o.surface() == surface)
        else {
            return;
        };
        let overlay = &mut show.overlays[index];
        overlay.schedule(Duration::from_secs(1) / self.config.fps);
        if let Err(error) = overlay.draw(qh, &self.tools, &show.theme, opacity)
        {
            anstream::eprintln!("rayust: {ERROR}error:{ERROR:#} {error:#}");
            show.overlays.remove(index);
        }
    }
}

/// For the objects whose events, if any, do not matter here.
pub struct NoEvents;

impl<I: Proxy> Dispatch2<I, App> for NoEvents {
    fn event(
        &self,
        _: &mut App,
        _: &I,
        _: I::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

/// The desktop says that you are away, or back.
struct IdleEvents;

impl Dispatch2<ExtIdleNotificationV1, App> for IdleEvents {
    fn event(
        &self,
        app: &mut App,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _: &Connection,
        qh: &QueueHandle<App>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => app.on_idle(qh),
            ext_idle_notification_v1::Event::Resumed => app.stop(),
            _ => {}
        }
    }
}

/// The desktop gives the scale of the screen this surface is on.
struct ScaleEvents(WlSurface);

impl Dispatch2<WpFractionalScaleV1, App> for ScaleEvents {
    fn event(
        &self,
        app: &mut App,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(overlay) = app.overlay(&self.0)
        {
            // The protocol sends it in units of 1/120.
            #[allow(clippy::cast_precision_loss)]
            overlay.set_scale(scale as f32 / 120.0);
        }
    }
}

impl CompositorHandler for App {
    // The fractional scale, which is more precise, is used instead.
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }

    /// The last frame is on the screen: draw the next one when it is due.
    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &WlSurface,
        _: u32,
    ) {
        let Some(due) = self.overlay(surface).and_then(|o| o.due) else {
            return;
        };
        let wait = due.saturating_duration_since(Instant::now() + EARLY);
        if wait.is_zero() {
            self.draw(qh, surface);
            return;
        }
        let next = self.after(wait, {
            let (qh, surface) = (qh.clone(), surface.clone());
            move |app| app.draw(&qh, &surface)
        });
        if let Err(error) = next {
            anstream::eprintln!("rayust: {ERROR}error:{ERROR:#} {error:#}");
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl LayerShellHandler for App {
    fn closed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
    ) {
        if let Some(show) = &mut self.show {
            show.overlays.retain(|o| o.surface() != layer.wl_surface());
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let surface = layer.wl_surface();
        let Some(overlay) = self.overlay(surface) else {
            return;
        };
        let first = overlay.due.is_none();
        overlay.set_size(configure.new_size);
        // Later frames are already asked for, one after the other.
        if first {
            self.draw(qh, surface);
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        output: WlOutput,
    ) {
        self.cover(qh, output);
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: WlOutput,
    ) {
        if let Some(show) = &mut self.show {
            show.overlays.retain(|o| o.output != output);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.tools.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState];
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
