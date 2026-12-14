//! A test app: an ordinary Wayland client on the public socket, with no
//! special rights, that fills its window with one bright colour and writes
//! down everything the compositor tells it.
//!
//! What it is told shows what the compositor let it do: whether it was
//! asked to draw (frame callbacks), whether it got the keyboard, which keys
//! reached it and which protocols it could see.

use std::{
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::EventLoop,
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

/// The colour the test app fills its window with: pure magenta, which
/// nothing else in the system draws.
pub const COLOUR: [u8; 3] = [0xff, 0x00, 0xff];

/// Whether a pixel is the test app's colour.
pub fn is_app_colour(pixel: [u8; 3]) -> bool {
    pixel[0] > 0xf0 && pixel[1] < 0x10 && pixel[2] > 0xf0
}

/// Everything the test app was told.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// The interface names of every global the app could see.
    pub globals: Vec<String>,
    /// The compositor sent the first configure.
    pub configured: bool,
    /// How many frame callbacks arrived: each means "draw your next frame".
    pub frames: u64,
    /// The app has the keyboard now.
    pub has_keyboard: bool,
    /// The app had the keyboard at some point.
    pub ever_had_keyboard: bool,
    /// The pointer entered the app's window at some point.
    pub pointer_entered: bool,
    /// The keysyms of the keys pressed while the app had the keyboard.
    pub keys: Vec<u32>,
    /// The compositor asked the app to close.
    pub close_requested: bool,
    /// The app stopped because something went wrong.
    pub error: Option<String>,
}

/// A running test app. Dropping it, or calling [`App::close`], ends it and
/// its connection, which is how an app quits.
pub struct App {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// The app's end of its connection, kept to shut it down, which wakes
    /// the app's thread even while it waits on a compositor that hangs.
    connection: UnixStream,
}

impl App {
    /// Connects to the compositor's public socket at `socket` and opens a
    /// window with `title`.
    pub fn open(socket: &Path, title: &str) -> Result<Self, String> {
        let stream = UnixStream::connect(socket)
            .map_err(|e| format!("cannot connect to {}: {e}", socket.display()))?;
        let connection = stream.try_clone().map_err(|e| e.to_string())?;
        let seen = Arc::new(Mutex::new(Seen::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (seen, stop, title) = (seen.clone(), stop.clone(), title.to_owned());
            std::thread::spawn(move || {
                if let Err(error) = run(stream, &title, seen.clone(), &stop) {
                    lock(&seen).error = Some(error);
                }
            })
        };
        Ok(Self {
            seen,
            stop,
            thread: Some(thread),
            connection,
        })
    }

    /// What the app was told so far.
    pub fn seen(&self) -> Seen {
        lock(&self.seen).clone()
    }

    /// Ends the app and its connection.
    pub fn close(mut self) {
        self.stop_now();
    }

    fn stop_now(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.connection.shutdown(Shutdown::Both);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop_now();
    }
}

fn lock(seen: &Mutex<Seen>) -> std::sync::MutexGuard<'_, Seen> {
    seen.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn run(
    stream: UnixStream,
    title: &str,
    seen: Arc<Mutex<Seen>>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let connection = Connection::from_socket(stream).map_err(|e| e.to_string())?;
    let (globals, queue) =
        registry_queue_init::<TestApp>(&connection).map_err(|e| e.to_string())?;
    lock(&seen).globals = globals
        .contents()
        .with_list(|list| list.iter().map(|global| global.interface.clone()).collect());
    let qh = queue.handle();
    let mut event_loop: EventLoop<TestApp> = EventLoop::try_new().map_err(|e| e.to_string())?;
    WaylandSource::new(connection.clone(), queue)
        .insert(event_loop.handle())
        .map_err(|e| e.to_string())?;

    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let xdg_shell = XdgShell::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let window =
        xdg_shell.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    window.set_title(title);
    window.set_app_id("org.example.e2e");
    window.commit();

    let mut app = TestApp {
        registry: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        pool: SlotPool::new(64 * 64 * 4, &shm).map_err(|e| e.to_string())?,
        shm,
        window,
        size: (64, 64),
        keyboard: None,
        pointer: None,
        seen,
        quit: false,
    };
    while !stop.load(Ordering::SeqCst) && !app.quit {
        event_loop
            .dispatch(Duration::from_millis(20), &mut app)
            .map_err(|e| format!("the connection failed: {e}"))?;
    }
    Ok(())
}

struct TestApp {
    registry: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    size: (u32, u32),
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    seen: Arc<Mutex<Seen>>,
    quit: bool,
}

impl TestApp {
    /// Fills the window with the test colour and asks for the next frame.
    fn draw(&mut self, qh: &QueueHandle<Self>) {
        let (width, height) = (self.size.0.max(1), self.size.1.max(1));
        let stride = width as i32 * 4;
        let Ok((buffer, canvas)) = self.pool.create_buffer(
            width as i32,
            height as i32,
            stride,
            wl_shm::Format::Argb8888,
        ) else {
            lock(&self.seen).error = Some("cannot make a buffer".to_owned());
            self.quit = true;
            return;
        };
        let [r, g, b] = COLOUR;
        for pixel in canvas.chunks_exact_mut(4) {
            pixel.copy_from_slice(&[b, g, r, 0xff]);
        }
        let surface = self.window.wl_surface();
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.frame(qh, FrameCallbackData(surface.clone()));
        if buffer.attach_to(surface).is_err() {
            lock(&self.seen).error = Some("cannot attach a buffer".to_owned());
            self.quit = true;
            return;
        }
        self.window.commit();
    }
}

impl CompositorHandler for TestApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        lock(&self.seen).frames += 1;
        self.draw(qh);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for TestApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl WindowHandler for TestApp {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        lock(&self.seen).close_requested = true;
        self.quit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let first = !lock(&self.seen).configured;
        lock(&self.seen).configured = true;
        self.size = (
            configure.new_size.0.map_or(self.size.0, |w| w.get()),
            configure.new_size.1.map_or(self.size.1, |h| h.get()),
        );
        if first {
            self.draw(qh);
        }
    }
}

impl SeatHandler for TestApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
        }
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            pointer.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for TestApp {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if self.window.wl_surface() == surface {
            let mut seen = lock(&self.seen);
            seen.has_keyboard = true;
            seen.ever_had_keyboard = true;
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.window.wl_surface() == surface {
            lock(&self.seen).has_keyboard = false;
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        lock(&self.seen).keys.push(event.keysym.raw());
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for TestApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        if events.iter().any(|event| {
            &event.surface == self.window.wl_surface()
                && matches!(event.kind, PointerEventKind::Enter { .. })
        }) {
            lock(&self.seen).pointer_entered = true;
        }
    }
}

impl ShmHandler for TestApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for TestApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(TestApp);
delegate_dispatch2!(TestApp);

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A compositor that takes the connection and never answers must not
    /// keep the test from ending.
    #[test]
    fn an_app_waiting_on_a_silent_compositor_can_be_closed() {
        let folder = std::env::temp_dir().join(format!("e2e-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("silent");
        let _listener = UnixListener::bind(&path).unwrap();
        let app = App::open(&path, "silent").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            app.close();
            let _ = done.send(());
        });
        let closed = finished.recv_timeout(Duration::from_secs(5)).is_ok();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(closed, "closing the app hung");
    }
}
