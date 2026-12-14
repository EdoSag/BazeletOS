//! The compositor's state and the rules that tie its parts together.

use std::{ffi::OsString, sync::Arc, time::Instant};

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{
        LayerSurface, PopupManager, Space, Window, WindowSurfaceType, layer_map_for_output,
        utils::under_from_surface_tree,
    },
    input::{Seat, SeatState},
    output::Output,
    reexports::{
        calloop::{LoopSignal, ping::Ping},
        wayland_protocols::{
            ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
            xdg::shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        input_method::InputMethodManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        session_lock::{LockSurface, SessionLockManagerState},
        shell::{
            wlr_layer::{Layer, WlrLayerShellState},
            xdg::XdgShellState,
        },
        shm::ShmState,
        text_input::TextInputManagerState,
    },
};

use control::{AppEntry, AppId};
use smithay::wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData};

use crate::{apps::Apps, session::Session, touch::MouseAsFinger};

/// Everything the compositor keeps between events.
pub struct State {
    /// When the compositor started. Frame times are measured from here.
    pub start_time: Instant,
    /// The name of the socket apps connect to.
    pub socket_name: OsString,
    /// Handle to the Wayland display.
    pub display_handle: DisplayHandle,
    /// Stops the event loop.
    pub loop_signal: LoopSignal,

    /// The app on screen, if any. Only the shown app is in the space; the
    /// others keep running out of sight.
    pub space: Space<Window>,
    /// Every open app, shown or not.
    pub apps: Apps<Window>,
    /// Open popups, such as menus.
    pub popups: PopupManager,

    /// Whether the session is locked.
    pub session: Session,
    /// The lock object of the client that holds the lock.
    pub lock_holder: Option<ExtSessionLockV1>,
    /// The surface the lock screen draws on.
    pub lock_surface: Option<LockSurface>,

    /// Protocol state: `wl_compositor`.
    pub compositor_state: CompositorState,
    /// Protocol state: `xdg_wm_base`, used by apps.
    pub xdg_shell_state: XdgShellState,
    /// Protocol state: layer shell, used by the home screen.
    pub layer_shell_state: WlrLayerShellState,
    /// Protocol state: session lock, used by the lock screen.
    pub session_lock_state: SessionLockManagerState,
    /// Protocol state: text input, used by apps with text fields. Kept
    /// alive, never read.
    pub _text_input_state: TextInputManagerState,
    /// Protocol state: input method, used by the on-screen keyboard only.
    /// Kept alive, never read.
    pub _input_method_state: InputMethodManagerState,
    /// Protocol state: shared memory buffers.
    pub shm_state: ShmState,
    /// Protocol state: outputs. Kept alive, never read.
    pub _output_manager_state: OutputManagerState,
    /// Protocol state: seats.
    pub seat_state: SeatState<State>,
    /// Protocol state: clipboard and drag and drop.
    pub data_device_state: DataDeviceState,
    /// The one seat: keyboard, touch, and a pointer unless the mouse acts
    /// as a finger.
    pub seat: Seat<State>,
    /// Set when the mouse acts as a finger (`--touch`).
    pub mouse_as_finger: Option<MouseAsFinger>,
    /// Set by the winit backend, whose touch events need fixing up: see
    /// `touch_location` and `winit_touch_frame` in `input.rs`.
    pub winit_touch: bool,
    /// Where the mouse is, once a mouse has moved. The screen backend
    /// draws a cursor there, because no desktop under it does.
    pub cursor: Option<Point<f64, Logical>>,
    /// Wakes the backend to draw a frame. The backend sets it; until then
    /// asking for a frame does nothing.
    pub redraw: Option<Ping>,
}

/// What rights a client's connection has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClientRole {
    /// An app on the public socket: no special rights.
    #[default]
    App,
    /// The shell, started by the compositor: may use layer shell.
    Shell,
    /// The lock screen, started by the compositor: may lock the session.
    LockScreen,
    /// The on-screen keyboard, started by the compositor: may act as an
    /// input method, and draws on a layer surface.
    Keyboard,
}

/// What the compositor knows about each connected client.
#[derive(Default)]
pub struct ClientState {
    /// Per-client state of `wl_compositor`.
    pub compositor_state: CompositorClientState,
    /// What this client may do.
    pub role: ClientRole,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

fn role(client: &Client) -> ClientRole {
    client
        .get_data::<ClientState>()
        .map(|data| data.role)
        .unwrap_or_default()
}

impl ClientRole {
    /// Layer shell lets a client cover the screen above or below apps: the
    /// shell draws the home screen and bar with it, and the keyboard its
    /// keys along the bottom edge.
    const fn may_use_layer_shell(self) -> bool {
        matches!(self, Self::Shell | Self::Keyboard)
    }

    /// Session lock covers the screen and takes all input.
    const fn may_lock(self) -> bool {
        matches!(self, Self::LockScreen)
    }

    /// An input method reads what is typed into every app and types into
    /// it, so only the on-screen keyboard may be one (ADR 0009).
    const fn may_be_input_method(self) -> bool {
        matches!(self, Self::Keyboard)
    }
}

/// Whether a client may use layer shell.
pub fn may_use_layer_shell(client: &Client) -> bool {
    role(client).may_use_layer_shell()
}

/// Whether a client is the lock screen, which may lock the session.
pub fn is_lock_screen(client: &Client) -> bool {
    role(client).may_lock()
}

/// Whether a client is the on-screen keyboard, which may act as an input
/// method.
pub fn is_keyboard(client: &Client) -> bool {
    role(client).may_be_input_method()
}

/// A window's title, or its app ID if it has none, cut to fit a line of the
/// shell's protocol. Apps choose their titles, so this is untrusted text.
fn window_title(window: &Window) -> String {
    let Some(toplevel) = window.toplevel() else {
        return String::new();
    };
    let (title, app_id) = with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .map(|data| (data.title.clone(), data.app_id.clone()))
            .unwrap_or_default()
    });
    let text = title
        .filter(|t| !t.trim().is_empty())
        .or(app_id)
        .unwrap_or_default();
    control::safe_title(&text, control::MAX_LINE)
}

/// Whether a surface has a buffer attached, that is, has drawn something.
fn is_mapped(surface: &WlSurface) -> bool {
    with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false)
}

impl State {
    /// Creates the state and the protocol globals.
    ///
    /// With `mouse_as_finger`, clients get no pointer: the mouse's left
    /// button becomes a finger on a touch screen.
    pub fn new(
        display_handle: DisplayHandle,
        loop_signal: LoopSignal,
        socket_name: OsString,
        mouse_as_finger: bool,
    ) -> Self {
        let dh = &display_handle;

        let compositor_state = CompositorState::new::<Self>(dh);
        let xdg_shell_state = XdgShellState::new::<Self>(dh);
        // Layer shell and session lock let a client cover the screen and
        // take input, so only the programs the compositor started may see
        // them, and each only the one it needs.
        let layer_shell_state =
            WlrLayerShellState::new_with_filter::<Self, _>(dh, may_use_layer_shell);
        let session_lock_state = SessionLockManagerState::new::<Self, _>(dh, is_lock_screen);
        // Any app may ask for text input; only the on-screen keyboard may
        // answer as an input method (ADR 0009).
        let text_input_state = TextInputManagerState::new::<Self>(dh);
        let input_method_state = InputMethodManagerState::new::<Self, _>(dh, is_keyboard);
        let shm_state = ShmState::new::<Self>(dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(dh);
        let data_device_state = DataDeviceState::new::<Self>(dh);

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(dh, "seat0");
        seat.add_keyboard(Default::default(), 200, 25)
            .expect("the default keymap loads");
        // Touch is always offered: a phone has a touch screen, and so may
        // the desktop the compositor runs on.
        seat.add_touch();
        if !mouse_as_finger {
            seat.add_pointer();
        }

        Self {
            start_time: Instant::now(),
            socket_name,
            display_handle,
            loop_signal,
            space: Space::default(),
            apps: Apps::default(),
            popups: PopupManager::default(),
            session: Session::new(),
            lock_holder: None,
            lock_surface: None,
            compositor_state,
            xdg_shell_state,
            layer_shell_state,
            session_lock_state,
            _text_input_state: text_input_state,
            _input_method_state: input_method_state,
            shm_state,
            _output_manager_state: output_manager_state,
            seat_state,
            data_device_state,
            seat,
            mouse_as_finger: mouse_as_finger.then(MouseAsFinger::default),
            winit_touch: false,
            cursor: None,
            redraw: None,
        }
    }

    /// Asks the backend for a frame, because something on screen may have
    /// changed. Nothing is drawn while nothing asks, so an idle screen
    /// costs nothing (issue #11). Asking several times before the frame is
    /// drawn gives one frame.
    pub fn queue_redraw(&self) {
        if let Some(redraw) = &self.redraw {
            redraw.ping();
        }
    }

    /// The one output. The nested backend creates it before any client runs.
    pub fn output(&self) -> Option<Output> {
        self.space.outputs().next().cloned()
    }

    /// The area apps may use: the output minus what layer surfaces reserve.
    pub fn app_area(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.output()?;
        let geometry = self.space.output_geometry(&output)?;
        let zone = layer_map_for_output(&output).non_exclusive_zone();
        Some(Rectangle::new(geometry.loc + zone.loc, zone.size))
    }

    /// Makes a window fill the app area, the way apps do on a phone, and
    /// puts it on screen.
    pub fn fit_window(&mut self, window: &Window, activate: bool) {
        let Some(area) = self.app_area() else { return };
        self.size_window(window);
        self.space.map_element(window.clone(), area.loc, activate);
    }

    /// Tells a window the size of the app area, without putting it on
    /// screen.
    fn size_window(&self, window: &Window) {
        let Some(area) = self.app_area() else { return };
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.size = Some(area.size);
                state.bounds = Some(area.size);
                state.states.set(xdg_toplevel::State::Maximized);
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
    }

    /// Re-applies sizes after the output changed size.
    pub fn output_resized(&mut self) {
        self.queue_redraw();
        let Some(output) = self.output() else { return };
        layer_map_for_output(&output).arrange();
        self.refit_apps();
        self.configure_lock_surface();
    }

    /// Gives every app the current app area, after it changed.
    pub fn refit_apps(&mut self) {
        for window in self.apps.windows() {
            self.size_window(window);
        }
        if let (Some(window), Some(area)) = (self.apps.shown().cloned(), self.app_area()) {
            self.space.map_element(window, area.loc, false);
        }
    }

    /// Puts the shown app on screen and takes every other app off it, then
    /// moves the keyboard and pointer to match. A finger still down on an
    /// app that leaves the screen is cancelled, so a hidden app cannot go
    /// on following it or act on its lift.
    pub fn show_apps_on_screen(&mut self) {
        let shown = self.apps.shown().cloned();
        let on_screen: Vec<Window> = self.space.elements().cloned().collect();
        let mut hid_one = false;
        for window in on_screen {
            if Some(&window) != shown.as_ref() {
                self.space.unmap_elem(&window);
                hid_one = true;
            }
        }
        if hid_one {
            self.cancel_touches();
        }
        if let Some(window) = shown {
            self.fit_window(&window, true);
        }
        self.refresh_focus();
        self.refresh_pointer_focus();
    }

    /// Shows the home screen; open apps keep running. Refused while locked.
    pub fn go_home(&mut self) {
        if self.session.is_locked() {
            return;
        }
        self.apps.go_home();
        self.show_apps_on_screen();
    }

    /// Brings an open app to the front. Refused while locked.
    pub fn show_app(&mut self, id: AppId) {
        if self.session.is_locked() || !self.apps.show(id) {
            return;
        }
        self.show_apps_on_screen();
    }

    /// Asks an open app to close. Refused while locked.
    pub fn close_app(&mut self, id: AppId) {
        if self.session.is_locked() {
            return;
        }
        if let Some(toplevel) = self.apps.window(id).and_then(|w| w.toplevel()) {
            toplevel.send_close();
        }
    }

    /// The open apps as the shell is told about them.
    pub fn app_entries(&self) -> Vec<AppEntry> {
        self.apps
            .list()
            .map(|(id, window, shown)| AppEntry {
                id,
                shown,
                title: window_title(window),
            })
            .collect()
    }

    /// Tells the lock screen how large its surface must be.
    pub fn configure_lock_surface(&self) {
        let (Some(surface), Some(output)) = (&self.lock_surface, self.output()) else {
            return;
        };
        let Some(size) = self.space.output_geometry(&output).map(|g| g.size) else {
            return;
        };
        surface.with_pending_state(|state| {
            state.size = Some((size.w.max(0) as u32, size.h.max(0) as u32).into());
        });
        surface.send_configure();
    }

    /// Locks the session at once, before any lock screen runs: apps and the
    /// home screen leave the frame and stop getting input.
    pub fn lock_now(&mut self) {
        if !self.session.is_locked() {
            tracing::info!("locking the session");
            self.session.lock_now();
            self.refresh_focus();
            self.refresh_pointer_focus();
            self.cancel_touches();
        }
    }

    /// Notices when the lock screen went away without unlocking.
    pub fn check_lock_holder(&mut self) {
        if self
            .lock_holder
            .as_ref()
            .is_some_and(|lock| !lock.is_alive())
        {
            tracing::warn!("the lock screen went away; the session stays locked");
            self.lock_holder = None;
            self.lock_surface = None;
            self.session.holder_gone();
            self.refresh_focus();
        }
        if self
            .lock_surface
            .as_ref()
            .is_some_and(|surface| !surface.alive())
        {
            self.lock_surface = None;
        }
    }

    /// The surface that should have the keyboard right now.
    fn focus_target(&self) -> Option<WlSurface> {
        if self.session.is_locked() {
            return self
                .lock_surface
                .as_ref()
                .filter(|surface| surface.alive())
                .map(|surface| surface.wl_surface().clone());
        }
        // Only a window that has drawn something can take the keyboard. Some
        // clients crash if they get the keyboard before their first frame.
        self.space
            .elements()
            .rev()
            .filter_map(|window| window.toplevel())
            .map(|toplevel| toplevel.wl_surface())
            .find(|surface| is_mapped(surface))
            .cloned()
    }

    /// Gives the keyboard to the lock screen while locked, otherwise to the
    /// app on top.
    pub fn refresh_focus(&mut self) {
        let target = self.focus_target();
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
    }

    /// The surface under a point, and where that surface is.
    ///
    /// While the session is locked this only ever returns the lock screen.
    pub fn surface_under(
        &self,
        point: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.session.is_locked() {
            let surface = self.lock_surface.as_ref().filter(|s| s.alive())?;
            return under_from_surface_tree(
                surface.wl_surface(),
                point,
                (0, 0),
                WindowSurfaceType::ALL,
            )
            .map(|(surface, location)| (surface, location.to_f64()));
        }

        let output = self.output()?;
        let output_location = self.space.output_geometry(&output)?.loc;
        let layers = layer_map_for_output(&output);
        let layer_under = |layer: Layer| {
            let found: &LayerSurface = layers.layer_under(layer, point)?;
            let location = layers.layer_geometry(found)?.loc + output_location;
            found
                .surface_under(point - location.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, offset)| (surface, (offset + location).to_f64()))
        };

        layer_under(Layer::Overlay)
            .or_else(|| layer_under(Layer::Top))
            .or_else(|| {
                let (window, location) = self.space.element_under(point)?;
                window
                    .surface_under(point - location.to_f64(), WindowSurfaceType::ALL)
                    .map(|(surface, offset)| (surface, (offset + location).to_f64()))
            })
            .or_else(|| layer_under(Layer::Bottom))
            .or_else(|| layer_under(Layer::Background))
    }

    /// Asks the app on screen to close.
    pub fn close_top_window(&mut self) {
        if let Some(toplevel) = self.apps.shown().and_then(|w| w.toplevel()) {
            toplevel.send_close();
        }
    }

    /// Inserts a client that connected to the public socket.
    pub fn insert_app_client(&mut self, stream: std::os::unix::net::UnixStream) {
        if let Err(error) = self
            .display_handle
            .insert_client(stream, Arc::new(ClientState::default()))
        {
            tracing::warn!(%error, "could not add a client");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClientRole;

    const ALL: [ClientRole; 4] = [
        ClientRole::App,
        ClientRole::Shell,
        ClientRole::LockScreen,
        ClientRole::Keyboard,
    ];

    #[test]
    fn only_the_keyboard_may_be_an_input_method() {
        let allowed: Vec<_> = ALL
            .into_iter()
            .filter(|r| r.may_be_input_method())
            .collect();
        assert_eq!(allowed, [ClientRole::Keyboard]);
    }

    #[test]
    fn only_the_lock_screen_may_lock() {
        let allowed: Vec<_> = ALL.into_iter().filter(|r| r.may_lock()).collect();
        assert_eq!(allowed, [ClientRole::LockScreen]);
    }

    #[test]
    fn apps_and_the_lock_screen_get_no_layer_shell() {
        let allowed: Vec<_> = ALL
            .into_iter()
            .filter(|r| r.may_use_layer_shell())
            .collect();
        assert_eq!(allowed, [ClientRole::Shell, ClientRole::Keyboard]);
    }

    #[test]
    fn a_client_without_a_role_is_an_app() {
        assert_eq!(ClientRole::default(), ClientRole::App);
    }
}
