//! Runs a program's screens as Wayland surfaces.
//!
//! The toolkit (iced) lays out and draws each screen in software, and this
//! module shows the result on a Wayland surface and feeds pointer and touch
//! input back.
//! It exists because the toolkit's own window code cannot create the two
//! kinds of surface the system shell needs: a session lock surface and a
//! layer surface.
//!
//! Touch reaches screens as the toolkit's own touch events, so buttons react
//! to a tap and scrollable lists follow a dragging finger.
//!
//! Keys reach the screen that has the keyboard as the toolkit's keyboard
//! events, so text fields can be typed into; held keys repeat. A program
//! also gets the few keys in [`Key`] through [`Program::key`], for the PIN
//! keypad.
//!
//! When a text field has focus, the runtime asks the compositor for the
//! on-screen keyboard through `text-input-v3`, marking password fields, and
//! gives the text the keyboard types to the field (ADR 0009).
//!
//! The on-screen keyboard itself runs on this module too, as
//! [`Kind::Keyboard`]: it is the input method, shown along the bottom edge
//! only while a text field wants text, and what it types goes to that field.
//!
//! A screen is drawn only when something changed it, and then only the
//! parts that changed are drawn again and sent to the compositor (issue
//! #11).
//!
//! Limits, to be lifted as later milestones need them: one output, and the
//! keyboard cannot delete around the cursor (the toolkit does not report
//! the text there).

use std::{
    borrow::Cow,
    os::fd::OwnedFd,
    time::{Duration, SystemTime},
};

use iced_core::{
    Color, Event, Font, Pixels, Point, Size, clipboard, mouse,
    renderer::{Headless, Style},
    theme::{Base, Palette},
    time::Instant,
    window,
};
use iced_runtime::{UserInterface, user_interface::Cache};

use crate::{
    canvas::Canvas,
    fingers::Fingers,
    input_method::InputMethodState,
    keys::{self, Press},
    text_input::{Request, TextInput, Wanted},
};
use iced_core::input_method::{InputMethod, Purpose};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        touch::TouchHandler,
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_keyboard::WlKeyboard, wl_output::WlOutput, wl_pointer::WlPointer, wl_seat::WlSeat,
        wl_shm, wl_surface::WlSurface, wl_touch::WlTouch,
    },
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
};

/// The renderer every screen is drawn with.
pub type Renderer = iced_tiny_skia::Renderer;
/// The theme type of every screen.
pub type Theme = iced_core::Theme;
/// A piece of user interface that produces messages of type `M`.
pub type Element<'a, M> = iced_core::Element<'a, M, Theme, Renderer>;

pub use crate::input_method::{Field, FieldKind};

/// The name of the bundled font family.
pub const FONT_FAMILY: &str = "Heebo";
/// The regular weight of the bundled font.
pub const FONT: Font = Font::with_name(FONT_FAMILY);
/// The bold weight of the bundled font.
pub const FONT_BOLD: Font = Font {
    weight: iced_core::font::Weight::Bold,
    ..Font::with_name(FONT_FAMILY)
};

const FONT_REGULAR_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Heebo-Regular.ttf");
const FONT_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Heebo-Bold.ttf");
const TEXT_SIZE: f32 = 16.0;
/// The height of the bar along the bottom edge, in logical pixels.
pub const BAR_HEIGHT: u32 = 56;
/// The height of the status bar along the top edge, in logical pixels.
pub const STATUS_HEIGHT: u32 = 28;
/// The height of the on-screen keyboard, in logical pixels.
pub const KEYBOARD_HEIGHT: u32 = 232;
/// The size of an app window before the compositor says otherwise.
const DEFAULT_WINDOW_SIZE: (u32, u32) = (400, 800);

/// The system's dark theme.
pub fn theme() -> Theme {
    Theme::custom(
        "System dark",
        Palette {
            background: Color::from_rgb8(0x10, 0x13, 0x18),
            text: Color::from_rgb8(0xf2, 0xf4, 0xf7),
            primary: Color::from_rgb8(0x4f, 0x9c, 0xf9),
            success: Color::from_rgb8(0x4c, 0xc3, 0x6b),
            warning: Color::from_rgb8(0xf5, 0x9e, 0x0b),
            danger: Color::from_rgb8(0xff, 0x6b, 0x6b),
        },
    )
}

/// Loads the bundled font and creates a renderer that uses it.
pub fn renderer() -> Renderer {
    {
        let mut fonts = iced_graphics::text::font_system()
            .write()
            .expect("the font system lock is not poisoned");
        fonts.load_font(Cow::Borrowed(FONT_REGULAR_BYTES));
        fonts.load_font(Cow::Borrowed(FONT_BOLD_BYTES));
    }
    Renderer::new(FONT, Pixels(TEXT_SIZE))
}

/// Lays out and draws one screen into RGBA pixels, without any display.
///
/// This is what the runtime does for every frame, and what tests use to
/// check a screen.
pub fn render<M>(
    renderer: &mut Renderer,
    theme: &Theme,
    element: Element<'_, M>,
    size: (u32, u32),
    scale: u32,
) -> Vec<u8> {
    let mut interface = UserInterface::build(
        element,
        Size::new(size.0 as f32, size.1 as f32),
        Cache::default(),
        renderer,
    );
    draw(&mut interface, renderer, theme, mouse::Cursor::Unavailable);
    // The renderer only points at the laid out text, which the interface
    // owns: dropped before the screenshot, no text would be drawn.
    let pixels = screenshot(renderer, theme, size, scale);
    drop(interface);
    pixels
}

/// One input event and where the pointer or finger was when it happened.
pub type Input = (Event, mouse::Cursor);

/// Gives a screen's widgets each event with its own cursor, collecting the
/// messages they produce.
///
/// Events are applied one at a time because a quick tap can arrive as a
/// press and a lift in one batch, and each must be checked against where
/// the finger was at that moment.
pub(crate) fn apply<M>(
    interface: &mut UserInterface<'_, M, Theme, Renderer>,
    renderer: &mut Renderer,
    clipboard: &mut Clipboard,
    input: &[Input],
    messages: &mut Vec<M>,
) {
    for (event, cursor) in input {
        let _ = interface.update(
            std::slice::from_ref(event),
            *cursor,
            renderer,
            clipboard,
            messages,
        );
    }
}

/// The program's own clipboard, so cut, copy and paste work inside it.
///
/// It is not shared with other apps yet: that needs the compositor's data
/// device, which is later work. Text fields for secrets never copy into it.
#[derive(Debug, Default)]
pub struct Clipboard {
    standard: Option<String>,
    primary: Option<String>,
}

impl clipboard::Clipboard for Clipboard {
    fn read(&self, kind: clipboard::Kind) -> Option<String> {
        match kind {
            clipboard::Kind::Standard => self.standard.clone(),
            clipboard::Kind::Primary => self.primary.clone(),
        }
    }

    fn write(&mut self, kind: clipboard::Kind, contents: String) {
        match kind {
            clipboard::Kind::Standard => self.standard = Some(contents),
            clipboard::Kind::Primary => self.primary = Some(contents),
        }
    }
}

/// Feeds input to a screen without any display and returns the messages
/// it produced. This is what the runtime does with real input, and what
/// tests use to tap and drag on a screen. The screen gets a clipboard of
/// its own that lasts for this input.
pub fn feed<M>(
    renderer: &mut Renderer,
    element: Element<'_, M>,
    size: (u32, u32),
    input: &[Input],
) -> Vec<M> {
    let mut interface = UserInterface::build(
        element,
        Size::new(size.0 as f32, size.1 as f32),
        Cache::default(),
        renderer,
    );
    let mut messages = Vec::new();
    apply(
        &mut interface,
        renderer,
        &mut Clipboard::default(),
        input,
        &mut messages,
    );
    messages
}

fn finger_event(event: iced_core::touch::Event, position: Point) -> Input {
    (Event::Touch(event), mouse::Cursor::Available(position))
}

/// One finger tapping at `point`, as `wl_touch` delivers it.
pub fn tap(point: Point) -> Vec<Input> {
    let id = iced_core::touch::Finger(0);
    vec![
        finger_event(
            iced_core::touch::Event::FingerPressed {
                id,
                position: point,
            },
            point,
        ),
        finger_event(
            iced_core::touch::Event::FingerLifted {
                id,
                position: point,
            },
            point,
        ),
    ]
}

/// One finger pressing at `from`, moving to `to` in `steps` even steps,
/// and lifting there.
pub fn drag(from: Point, to: Point, steps: u32) -> Vec<Input> {
    let id = iced_core::touch::Finger(0);
    let steps = steps.max(1);
    let mut input = vec![finger_event(
        iced_core::touch::Event::FingerPressed { id, position: from },
        from,
    )];
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let position = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        input.push(finger_event(
            iced_core::touch::Event::FingerMoved { id, position },
            position,
        ));
    }
    input.push(finger_event(
        iced_core::touch::Event::FingerLifted { id, position: to },
        to,
    ));
    input
}

pub(crate) fn draw<M>(
    interface: &mut UserInterface<'_, M, Theme, Renderer>,
    renderer: &mut Renderer,
    theme: &Theme,
    cursor: mouse::Cursor,
) -> InputMethod {
    let mut ignored = Vec::new();
    // Text fields say on each redraw whether they want text, and where
    // their cursor is.
    let (state, _) = interface.update(
        &[Event::Window(
            window::Event::RedrawRequested(Instant::now()),
        )],
        cursor,
        renderer,
        &mut clipboard::Null,
        &mut ignored,
    );
    interface.draw(
        renderer,
        theme,
        &Style {
            text_color: theme.base().text_color,
        },
        cursor,
    );
    match state {
        iced_runtime::user_interface::State::Updated { input_method, .. } => input_method,
        iced_runtime::user_interface::State::Outdated => InputMethod::Disabled,
    }
}

fn screenshot(renderer: &mut Renderer, theme: &Theme, size: (u32, u32), scale: u32) -> Vec<u8> {
    renderer.screenshot(
        Size::new(size.0 * scale, size.1 * scale),
        scale as f32,
        theme.base().background_color,
    )
}

/// Which surface a screen is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The lock screen. Covers everything while the session is locked.
    Lock,
    /// The home screen. Sits behind all apps.
    Home,
    /// The bar along the bottom edge, above apps, with the buttons that go
    /// home and show the open apps. Apps are sized to leave it room.
    Bar,
    /// The status bar along the top edge, above apps, with the clock, the
    /// network and the battery. Apps are sized to leave it room.
    Status,
    /// An ordinary app window.
    Window,
    /// The on-screen keyboard along the bottom edge, above the bar.
    Keyboard,
}

/// Something a program asks the runtime to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Give up the session lock. Lock screen only; the compositor accepts it
    /// only after `authd` granted it.
    Unlock,
    /// Stop the program.
    Exit,
    /// Type this text into the field the keyboard is typing into. On-screen
    /// keyboard only; does nothing while no field is active.
    Type(String),
    /// Take the on-screen keyboard off the screen until the next field
    /// wants text. On-screen keyboard only.
    HideKeyboard,
}

/// A key from a hardware keyboard. Only the keys a keypad needs, for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A digit, 0 to 9, from the main row or the number pad.
    Digit(u8),
    /// Delete the last character.
    Backspace,
    /// Confirm.
    Enter,
}

impl Key {
    /// The key for a keysym, if it is one of ours.
    #[must_use]
    pub fn from_keysym(keysym: u32) -> Option<Self> {
        // Values from xkbcommon-keysyms.h.
        const DIGIT_0: u32 = 0x30;
        const KP_0: u32 = 0xffb0;
        const BACKSPACE: u32 = 0xff08;
        const RETURN: u32 = 0xff0d;
        const KP_ENTER: u32 = 0xff8d;
        match keysym {
            DIGIT_0..=0x39 => Some(Self::Digit((keysym - DIGIT_0) as u8)),
            KP_0..=0xffb9 => Some(Self::Digit((keysym - KP_0) as u8)),
            BACKSPACE => Some(Self::Backspace),
            RETURN | KP_ENTER => Some(Self::Enter),
            _ => None,
        }
    }
}

/// A program with one or more screens.
pub trait Program {
    /// What the screens send back when the user does something.
    type Message;

    /// Builds the screen for a surface.
    fn view(&self, role: Role) -> Element<'_, Self::Message>;

    /// Reacts to a message.
    fn update(&mut self, message: Self::Message) -> Vec<Action>;

    /// Called at the interval set in [`Config::tick`], for clocks and the like.
    fn tick(&mut self) {}

    /// A key was pressed while one of the program's surfaces had the
    /// keyboard.
    fn key(&mut self, _key: Key) -> Vec<Action> {
        Vec::new()
    }

    /// The file in [`Config::watch`] has something to read.
    fn readable(&mut self) -> Vec<Action> {
        Vec::new()
    }

    /// The file in [`Config::wake`] has something to read: another thread
    /// of the program has news. Read the file empty, or this is called
    /// again at once.
    fn woken(&mut self) -> Vec<Action> {
        Vec::new()
    }

    /// On-screen keyboard only: the text field it types into changed, or
    /// `None` if no field wants text any more. The keyboard is on screen
    /// exactly while there is a field.
    fn text_field(&mut self, _field: Option<Field>) {}
}

/// What kind of program to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An app with one window.
    App,
    /// The home screen behind all apps, and above them the status bar along
    /// the top edge and the bar along the bottom edge. Needs the shell's
    /// connection.
    Home,
    /// The lock screen. Takes the session lock as soon as it starts, and
    /// stops if it cannot. Needs the lock screen's connection.
    Lock,
    /// The on-screen keyboard: the input method, drawn along the bottom
    /// edge while a text field wants text. Needs the keyboard's connection.
    Keyboard,
}

/// How to run a program.
#[derive(Debug)]
pub struct Config {
    /// App or shell.
    pub kind: Kind,
    /// The app ID, from the `branding` crate.
    pub app_id: String,
    /// The window title.
    pub title: String,
    /// How often to call [`Program::tick`].
    pub tick: Option<Tick>,
    /// A file to watch, such as a control socket. [`Program::readable`] is
    /// called when it has something to read.
    pub watch: Option<OwnedFd>,
    /// A second file to watch, that another thread of the program writes
    /// to when it has news. [`Program::woken`] is called when it has
    /// something to read.
    pub wake: Option<OwnedFd>,
}

/// When to call [`Program::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// After every interval of this length.
    Every(Duration),
    /// Just after the clock turns to a new minute, for a clock that shows
    /// hours and minutes. The program wakes once a minute, not once a
    /// second.
    EachMinute,
}

impl Tick {
    /// How long to wait for the next tick, `since_epoch` being the wall
    /// clock time now.
    fn wait(self, since_epoch: Duration) -> Duration {
        match self {
            Self::Every(interval) => interval,
            Self::EachMinute => {
                const MINUTE: u128 = 60_000;
                // Wakes a little after the minute starts, never before it,
                // so the new minute is what the clock reads.
                const LATE: u64 = 20;
                let into = (since_epoch.as_millis() % MINUTE) as u64;
                Duration::from_millis(MINUTE as u64 - into + LATE)
            }
        }
    }
}

/// The wall clock, as time since the Unix epoch.
fn since_epoch() -> Duration {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
}

/// Why a program could not run.
pub type Error = Box<dyn std::error::Error>;

/// Runs a program until it exits or the compositor goes away.
pub fn run<P: Program + 'static>(program: P, config: Config) -> Result<(), Error> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&connection)?;
    let qh: QueueHandle<Runtime<P>> = queue.handle();

    let shm = Shm::bind(&globals, &qh)?;
    let mut event_loop: EventLoop<'static, Runtime<P>> = EventLoop::try_new()?;
    let mut runtime = Runtime {
        program,
        theme: theme(),
        renderer: renderer(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)?,
        pool: SlotPool::new(
            (DEFAULT_WINDOW_SIZE.0 * DEFAULT_WINDOW_SIZE.1 * 4) as usize,
            &shm,
        )?,
        shm,
        lock_manager: SessionLockState::new(&globals, &qh),
        lock: None,
        pointer: None,
        touch: None,
        fingers: Fingers::default(),
        keyboard: None,
        keyboard_focus: None,
        modifiers: iced_core::keyboard::Modifiers::empty(),
        loop_handle: event_loop.handle(),
        clipboard: Clipboard::default(),
        // Optional: without it, text fields still take hardware keys.
        text_input_manager: globals.bind(&qh, 1..=1, ()).ok(),
        text_input: None,
        text_input_surface: None,
        text_input_state: TextInput::default(),
        input_method: None,
        input_method_state: InputMethodState::default(),
        layers: None,
        namespace: config.app_id.clone(),
        pending: Vec::new(),
        views: Vec::new(),
        exit: false,
    };

    // Learn about the outputs before creating surfaces on them.
    queue.roundtrip(&mut runtime)?;

    match config.kind {
        Kind::App => {
            let shell = XdgShell::bind(&globals, &qh)?;
            let surface = runtime.compositor.create_surface(&qh);
            let window = shell.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_title(config.title.clone());
            window.set_app_id(config.app_id.clone());
            window.commit();
            runtime
                .views
                .push(View::new(Role::Window, Keep::Window(window)));
        }
        Kind::Lock => runtime.lock_session(&qh)?,
        Kind::Home => {
            let output = runtime.first_output()?;
            let layers = LayerShell::bind(&globals, &qh)?;
            let surface = runtime.compositor.create_surface(&qh);
            let layer = layers.create_layer_surface(
                &qh,
                surface,
                Layer::Background,
                Some(config.app_id.clone()),
                Some(&output),
            );
            layer.set_anchor(Anchor::all());
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            runtime
                .views
                .push(View::new(Role::Home, Keep::Layer(layer)));

            let surface = runtime.compositor.create_surface(&qh);
            let bar = layers.create_layer_surface(
                &qh,
                surface,
                Layer::Top,
                Some(format!("{}.Bar", config.app_id)),
                Some(&output),
            );
            bar.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            bar.set_size(0, BAR_HEIGHT);
            bar.set_exclusive_zone(BAR_HEIGHT as i32);
            bar.set_keyboard_interactivity(KeyboardInteractivity::None);
            bar.commit();
            runtime.views.push(View::new(Role::Bar, Keep::Layer(bar)));

            let surface = runtime.compositor.create_surface(&qh);
            let status = layers.create_layer_surface(
                &qh,
                surface,
                Layer::Top,
                Some(format!("{}.Status", config.app_id)),
                Some(&output),
            );
            status.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
            status.set_size(0, STATUS_HEIGHT);
            status.set_exclusive_zone(STATUS_HEIGHT as i32);
            status.set_keyboard_interactivity(KeyboardInteractivity::None);
            status.commit();
            runtime
                .views
                .push(View::new(Role::Status, Keep::Layer(status)));
        }
        Kind::Keyboard => {
            let manager: ZwpInputMethodManagerV2 = globals.bind(&qh, 1..=1, ())?;
            let seat = runtime
                .seats
                .seats()
                .next()
                .ok_or("the compositor has no seat")?;
            runtime.input_method = Some(manager.get_input_method(&seat, &qh, ()));
            // The keyboard's surface is made when a field wants text.
            runtime.layers = Some(LayerShell::bind(&globals, &qh)?);
        }
    }

    WaylandSource::new(connection.clone(), queue).insert(event_loop.handle())?;
    if let Some(fd) = config.watch {
        event_loop.handle().insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            |_, _, runtime| {
                let actions = runtime.program.readable();
                runtime.pending.extend(actions);
                runtime.mark_all_dirty();
                Ok(PostAction::Continue)
            },
        )?;
    }
    if let Some(fd) = config.wake {
        event_loop.handle().insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            |_, _, runtime| {
                let actions = runtime.program.woken();
                runtime.pending.extend(actions);
                runtime.mark_all_dirty();
                Ok(PostAction::Continue)
            },
        )?;
    }
    if let Some(tick) = config.tick {
        event_loop.handle().insert_source(
            Timer::from_duration(tick.wait(since_epoch())),
            move |_, _, runtime| {
                runtime.program.tick();
                runtime.mark_all_dirty();
                TimeoutAction::ToDuration(tick.wait(since_epoch()))
            },
        )?;
    }

    while !runtime.exit {
        event_loop.dispatch(None, &mut runtime)?;
        runtime.pump(&qh)?;
    }
    // Requests made just before exiting, such as an unlock, must reach the
    // compositor before the connection closes.
    connection.flush()?;
    Ok(())
}

/// The Wayland object that keeps a surface alive.
enum Keep {
    Lock(SessionLockSurface),
    Layer(LayerSurface),
    Window(Window),
}

/// One surface and the screen drawn on it.
struct View {
    role: Role,
    keep: Keep,
    /// Size in logical pixels. Zero until the compositor configures it.
    size: (u32, u32),
    scale: u32,
    cache: Cache,
    /// Where the pointer or a finger is, for drawing hover and press states.
    cursor: mouse::Cursor,
    events: Vec<Input>,
    /// Whether a text field on this screen wants text, as of the last draw.
    input_method: InputMethod,
    /// A finger or button went down on this screen since text input was
    /// last synced.
    pressed: bool,
    dirty: bool,
    /// A frame was shown and the compositor has not yet asked for the next.
    waiting_for_frame: bool,
    /// The last frame's pixels.
    canvas: Canvas,
    /// The compositor sent a configure since the last commit. A commit
    /// applies it, so the next frame is sent even if nothing changed.
    configured: bool,
}

impl View {
    fn new(role: Role, keep: Keep) -> Self {
        Self {
            role,
            keep,
            size: (0, 0),
            scale: 1,
            cache: Cache::default(),
            cursor: mouse::Cursor::Unavailable,
            events: Vec::new(),
            input_method: InputMethod::Disabled,
            pressed: false,
            dirty: false,
            waiting_for_frame: false,
            canvas: Canvas::new(),
            configured: false,
        }
    }

    fn surface(&self) -> &WlSurface {
        match &self.keep {
            Keep::Lock(surface) => surface.wl_surface(),
            Keep::Layer(surface) => surface.wl_surface(),
            Keep::Window(surface) => surface.wl_surface(),
        }
    }

    fn resize(&mut self, size: (u32, u32)) {
        self.configured = true;
        self.dirty = true;
        if size.0 > 0 && size.1 > 0 {
            self.size = size;
        }
    }
}

struct Runtime<P: Program> {
    program: P,
    theme: Theme,
    renderer: Renderer,

    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    lock_manager: SessionLockState,
    /// The session lock, while this program holds it.
    lock: Option<SessionLock>,
    pointer: Option<WlPointer>,
    touch: Option<WlTouch>,
    /// The fingers on this program's surfaces.
    fingers: Fingers<WlSurface>,
    keyboard: Option<WlKeyboard>,
    /// The surface that has the keyboard, if it is one of ours.
    keyboard_focus: Option<WlSurface>,
    /// The modifier keys held down.
    modifiers: iced_core::keyboard::Modifiers,
    /// For key repeat, which runs on the event loop.
    loop_handle: LoopHandle<'static, Runtime<P>>,
    clipboard: Clipboard,
    /// The input method, for the on-screen keyboard only.
    input_method: Option<ZwpInputMethodV2>,
    input_method_state: InputMethodState,
    /// Layer shell, kept by the on-screen keyboard to show itself.
    layers: Option<LayerShell>,
    /// The program's app ID, named on layer surfaces made later.
    namespace: String,
    /// Asks for the on-screen keyboard. `None` if the compositor has none.
    text_input_manager: Option<ZwpTextInputManagerV3>,
    text_input: Option<ZwpTextInputV3>,
    /// The surface the compositor says text input is for.
    text_input_surface: Option<WlSurface>,
    text_input_state: TextInput,
    /// Actions asked for outside a pointer event, applied on the next pump.
    pending: Vec<Action>,

    views: Vec<View>,
    exit: bool,
}

impl<P: Program + 'static> Runtime<P> {
    fn first_output(&self) -> Result<WlOutput, Error> {
        self.outputs
            .outputs()
            .next()
            .ok_or_else(|| "the compositor has no output".into())
    }

    fn view_mut(&mut self, surface: &WlSurface) -> Option<&mut View> {
        self.views.iter_mut().find(|view| view.surface() == surface)
    }

    fn mark_all_dirty(&mut self) {
        for view in &mut self.views {
            view.dirty = true;
        }
    }

    /// Takes the session lock and creates the lock screen surface.
    fn lock_session(&mut self, qh: &QueueHandle<Self>) -> Result<(), Error> {
        if self.lock.is_some() {
            return Ok(());
        }
        let output = self.first_output()?;
        let lock = self.lock_manager.lock(qh)?;
        let surface = self.compositor.create_surface(qh);
        let lock_surface = lock.create_lock_surface(surface, &output, qh);
        self.views
            .push(View::new(Role::Lock, Keep::Lock(lock_surface)));
        self.lock = Some(lock);
        Ok(())
    }

    /// Puts the on-screen keyboard on screen, if it is not there yet.
    fn show_keyboard(&mut self, qh: &QueueHandle<Self>) {
        if self.views.iter().any(|view| view.role == Role::Keyboard) {
            return;
        }
        let (Some(layers), Ok(output)) = (&self.layers, self.first_output()) else {
            return;
        };
        let surface = self.compositor.create_surface(qh);
        let layer = layers.create_layer_surface(
            qh,
            surface,
            Layer::Top,
            Some(self.namespace.clone()),
            Some(&output),
        );
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, KEYBOARD_HEIGHT);
        // Apps are made smaller so the keyboard does not cover them.
        layer.set_exclusive_zone(KEYBOARD_HEIGHT as i32);
        // Tapping the keyboard must not take the keyboard focus away from
        // the field being typed into.
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.views
            .push(View::new(Role::Keyboard, Keep::Layer(layer)));
    }

    /// Takes the on-screen keyboard off the screen.
    fn hide_keyboard(&mut self) {
        if self.views.iter().any(|view| view.role == Role::Keyboard) {
            self.lose_fingers();
            self.views.retain(|view| view.role != Role::Keyboard);
        }
    }

    /// Types text into the active field, quoting the batches seen so far so
    /// the compositor drops it if the field changed meanwhile.
    fn type_text(&mut self, text: String) {
        let Some(input_method) = &self.input_method else {
            return;
        };
        if self.input_method_state.field().is_none() || text.is_empty() {
            return;
        }
        input_method.commit_string(text);
        input_method.commit(self.input_method_state.serial());
    }

    fn unlock_session(&mut self) {
        if let Some(lock) = self.lock.take() {
            lock.unlock();
        }
        self.views.retain(|view| view.role != Role::Lock);
    }

    /// Handles queued input, lets the program react, and draws what changed.
    fn pump(&mut self, qh: &QueueHandle<Self>) -> Result<(), Error> {
        let mut messages = Vec::new();
        for view in &mut self.views {
            if view.events.is_empty() || view.size.0 == 0 {
                view.events.clear();
                continue;
            }
            let events = std::mem::take(&mut view.events);
            let mut interface = UserInterface::build(
                self.program.view(view.role),
                Size::new(view.size.0 as f32, view.size.1 as f32),
                std::mem::take(&mut view.cache),
                &mut self.renderer,
            );
            apply(
                &mut interface,
                &mut self.renderer,
                &mut self.clipboard,
                &events,
                &mut messages,
            );
            view.cache = interface.into_cache();
            // Hover and press states change how widgets look.
            view.dirty = true;
        }

        if !messages.is_empty() {
            self.mark_all_dirty();
        }
        let mut actions = std::mem::take(&mut self.pending);
        for message in messages {
            actions.extend(self.program.update(message));
        }
        for action in actions {
            match action {
                Action::Unlock => self.unlock_session(),
                Action::Exit => self.exit = true,
                Action::Type(text) => self.type_text(text),
                Action::HideKeyboard => self.hide_keyboard(),
            }
        }

        for index in 0..self.views.len() {
            let view = &self.views[index];
            if view.dirty && !view.waiting_for_frame && view.size.0 > 0 {
                self.draw_view(index, qh)?;
            }
        }
        self.sync_text_input();
        Ok(())
    }

    /// Tells the compositor whether the screen it gives text input to has
    /// a text field that wants text, so it can show the on-screen keyboard.
    fn sync_text_input(&mut self) {
        let Some(text_input) = &self.text_input else {
            return;
        };
        let focused = self
            .text_input_surface
            .as_ref()
            .and_then(|surface| self.views.iter().find(|view| view.surface() == surface));
        let wanted = focused.and_then(|view| Wanted::from_request(&view.input_method));
        // Tapping a field that has focus asks for the keyboard again, in
        // case it was hidden.
        if focused.is_some_and(|view| view.pressed) && wanted.is_some() {
            self.text_input_state.ask_again();
        }
        for view in &mut self.views {
            view.pressed = false;
        }
        let requests = self.text_input_state.update(wanted);
        if requests.is_empty() {
            return;
        }
        for request in requests {
            match request {
                Request::Enable => text_input.enable(),
                Request::Disable => text_input.disable(),
                Request::ContentType(purpose) => {
                    let (hint, purpose) = content_type(purpose);
                    text_input.set_content_type(hint, purpose);
                }
                Request::CursorRectangle(x, y, width, height) => {
                    text_input.set_cursor_rectangle(x, y, width, height);
                }
            }
        }
        text_input.commit();
    }

    fn draw_view(&mut self, index: usize, qh: &QueueHandle<Self>) -> Result<(), Error> {
        let view = &mut self.views[index];
        let mut interface = UserInterface::build(
            self.program.view(view.role),
            Size::new(view.size.0 as f32, view.size.1 as f32),
            std::mem::take(&mut view.cache),
            &mut self.renderer,
        );
        view.input_method = draw(&mut interface, &mut self.renderer, &self.theme, view.cursor);
        // Drawn while the interface is alive: the renderer only points at
        // the laid out text, which the interface owns.
        let changed = view.canvas.draw(
            &mut self.renderer,
            view.size,
            view.scale,
            self.theme.base().background_color,
        );
        view.cache = interface.into_cache();
        view.dirty = false;
        if changed.is_empty() && !view.configured {
            // Nothing on screen changed, so nothing is sent.
            return Ok(());
        }
        view.configured = false;

        let width = (view.size.0 * view.scale) as i32;
        let height = (view.size.1 * view.scale) as i32;
        let (buffer, pixels) =
            self.pool
                .create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)?;
        // The canvas keeps the whole frame in the buffer's byte order.
        pixels.copy_from_slice(view.canvas.pixels());

        let surface = view.surface();
        surface.set_buffer_scale(view.scale as i32);
        // The compositor redraws only what changed too.
        for rectangle in changed {
            surface.damage_buffer(
                rectangle.x as i32,
                rectangle.y as i32,
                rectangle.width as i32,
                rectangle.height as i32,
            );
        }
        surface.frame(qh, FrameCallbackData(surface.clone()));
        buffer.attach_to(surface)?;
        surface.commit();

        view.waiting_for_frame = true;
        Ok(())
    }
}

impl<P: Program + 'static> CompositorHandler for Runtime<P> {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        if let Some(view) = self.view_mut(surface) {
            view.scale = factor.max(1) as u32;
            view.dirty = true;
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wayland_client::protocol::wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _time: u32) {
        if let Some(view) = self.view_mut(surface) {
            view.waiting_for_frame = false;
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

impl<P: Program + 'static> OutputHandler for Runtime<P> {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl<P: Program + 'static> SeatHandler for Runtime<P> {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
        if capability == Capability::Touch && self.touch.is_none() {
            self.touch = self.seats.get_touch(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self
                .seats
                .get_keyboard_with_repeat(
                    qh,
                    &seat,
                    None,
                    self.loop_handle.clone(),
                    Box::new(|runtime, _, event| runtime.on_key(Press::Repeat, &event)),
                )
                .ok();
            if self.text_input.is_none()
                && let Some(manager) = &self.text_input_manager
            {
                self.text_input = Some(manager.get_text_input(&seat, qh, ()));
            }
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            pointer.release();
        }
        if capability == Capability::Touch
            && let Some(touch) = self.touch.take()
        {
            touch.release();
            self.lose_fingers();
        }
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

/// Linux input codes for the mouse buttons.
fn mouse_button(code: u32) -> mouse::Button {
    match code {
        0x110 => mouse::Button::Left,
        0x111 => mouse::Button::Right,
        0x112 => mouse::Button::Middle,
        other => mouse::Button::Other(other as u16),
    }
}

impl<P: Program + 'static> PointerHandler for Runtime<P> {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let Some(view) = self.view_mut(&event.surface) else {
                continue;
            };
            let position = Point::new(event.position.0 as f32, event.position.1 as f32);
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    view.cursor = mouse::Cursor::Available(position);
                    view.events.push((
                        Event::Mouse(mouse::Event::CursorMoved { position }),
                        view.cursor,
                    ));
                }
                PointerEventKind::Leave { .. } => {
                    view.cursor = mouse::Cursor::Unavailable;
                    view.events
                        .push((Event::Mouse(mouse::Event::CursorLeft), view.cursor));
                }
                PointerEventKind::Press { button, .. } => {
                    view.pressed = true;
                    view.cursor = mouse::Cursor::Available(position);
                    view.events.push((
                        Event::Mouse(mouse::Event::ButtonPressed(mouse_button(button))),
                        view.cursor,
                    ));
                }
                PointerEventKind::Release { button, .. } => {
                    view.events.push((
                        Event::Mouse(mouse::Event::ButtonReleased(mouse_button(button))),
                        view.cursor,
                    ));
                }
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    view.events.push((
                        Event::Mouse(mouse::Event::WheelScrolled {
                            delta: mouse::ScrollDelta::Pixels {
                                x: -horizontal.absolute as f32,
                                y: -vertical.absolute as f32,
                            },
                        }),
                        view.cursor,
                    ));
                }
            }
        }
    }
}

impl<P: Program + 'static> Runtime<P> {
    /// Queues a finger event for the screen it belongs to. While a finger
    /// is down its position is the cursor, so the screen draws the pressed
    /// state; once the last finger leaves, nothing is hovered.
    fn queue_finger(&mut self, routed: Option<(WlSurface, iced_core::touch::Event, Point)>) {
        let Some((surface, event, position)) = routed else {
            return;
        };
        let still_touched = self.fingers.any_on(&surface);
        let Some(view) = self.view_mut(&surface) else {
            return;
        };
        if matches!(event, iced_core::touch::Event::FingerPressed { .. }) {
            view.pressed = true;
        }
        let (input, cursor) = finger_event(event, position);
        view.events.push((input, cursor));
        view.cursor = if still_touched {
            cursor
        } else {
            mouse::Cursor::Unavailable
        };
    }

    /// Every finger is gone without being lifted: nothing pressed fires.
    fn lose_fingers(&mut self) {
        for routed in self.fingers.cancel() {
            self.queue_finger(Some(routed));
        }
    }
}

impl<P: Program + 'static> TouchHandler for Runtime<P> {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _serial: u32,
        _time: u32,
        surface: WlSurface,
        id: i32,
        position: (f64, f64),
    ) {
        let position = Point::new(position.0 as f32, position.1 as f32);
        let routed = self.fingers.down(id, surface, position);
        self.queue_finger(Some(routed));
    }

    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _serial: u32,
        _time: u32,
        id: i32,
    ) {
        let routed = self.fingers.up(id);
        self.queue_finger(routed);
    }

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _time: u32,
        id: i32,
        position: (f64, f64),
    ) {
        let position = Point::new(position.0 as f32, position.1 as f32);
        let routed = self.fingers.motion(id, position);
        self.queue_finger(routed);
    }

    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }

    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}

    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch) {
        self.lose_fingers();
    }
}

impl<P: Program + 'static> Runtime<P> {
    fn on_key(&mut self, press: Press, event: &KeyEvent) {
        self.queue_key(keys::key_event(
            press,
            event.raw_code,
            event.keysym,
            event.utf8.as_deref(),
            self.modifiers,
        ));
        // The keypad takes a digit once per press: holding a key must not
        // type the same digit of a PIN again.
        if press == Press::Down
            && let Some(key) = Key::from_keysym(event.keysym.raw())
        {
            let actions = self.program.key(key);
            self.pending.extend(actions);
            self.mark_all_dirty();
        }
    }

    /// Gives what the on-screen keyboard typed to the screen it is for.
    fn queue_input_method(&mut self, events: Vec<iced_core::input_method::Event>) {
        let Some(surface) = self.text_input_surface.clone() else {
            return;
        };
        if let Some(view) = self.view_mut(&surface) {
            let cursor = view.cursor;
            view.events.extend(
                events
                    .into_iter()
                    .map(|event| (Event::InputMethod(event), cursor)),
            );
        }
    }

    /// Gives a keyboard event to the screen that has the keyboard.
    fn queue_key(&mut self, event: iced_core::keyboard::Event) {
        let Some(surface) = self.keyboard_focus.clone() else {
            return;
        };
        if let Some(view) = self.view_mut(&surface) {
            let cursor = view.cursor;
            view.events.push((Event::Keyboard(event), cursor));
        }
    }
}

impl<P: Program + 'static> KeyboardHandler for Runtime<P> {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.keyboard_focus = Some(surface.clone());
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
    ) {
        // Modifiers held while the keyboard leaves must not stay held for
        // the screen it left.
        self.queue_key(iced_core::keyboard::Event::ModifiersChanged(
            iced_core::keyboard::Modifiers::empty(),
        ));
        if self.keyboard_focus.as_ref() == Some(surface) {
            self.keyboard_focus = None;
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.on_key(Press::Down, &event);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        // Only from compositors that send repeats themselves; otherwise
        // the repeat timer on the event loop calls `on_key`.
        self.on_key(Press::Repeat, &event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.on_key(Press::Up, &event);
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = keys::modifiers(
            modifiers.ctrl,
            modifiers.alt,
            modifiers.shift,
            modifiers.logo,
        );
        self.queue_key(iced_core::keyboard::Event::ModifiersChanged(self.modifiers));
    }
}

impl<P: Program + 'static> SessionLockHandler for Runtime<P> {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {}

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        // The compositor refused or ended the lock. A lock screen that
        // cannot lock must not keep running as if it had.
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        if let Some(view) = self.view_mut(surface.wl_surface()) {
            view.resize(configure.new_size);
        }
    }
}

impl<P: Program + 'static> LayerShellHandler for Runtime<P> {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if let Some(view) = self.view_mut(layer.wl_surface()) {
            view.resize(configure.new_size);
        }
    }
}

impl<P: Program + 'static> WindowHandler for Runtime<P> {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        if let Some(view) = self.view_mut(window.wl_surface()) {
            let width = configure
                .new_size
                .0
                .map_or(DEFAULT_WINDOW_SIZE.0, |w| w.get());
            let height = configure
                .new_size
                .1
                .map_or(DEFAULT_WINDOW_SIZE.1, |h| h.get());
            view.resize((width, height));
        }
    }
}

impl<P: Program + 'static> ShmHandler for Runtime<P> {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl<P: Program + 'static> ProvidesRegistryState for Runtime<P> {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

/// The content type the compositor passes to the keyboard. Secret fields
/// are passwords, hidden, and sensitive: the keyboard must not show, learn
/// or predict them (ADR 0009).
fn content_type(purpose: Purpose) -> (ContentHint, ContentPurpose) {
    match purpose {
        Purpose::Normal => (ContentHint::None, ContentPurpose::Normal),
        Purpose::Secure => (
            ContentHint::HiddenText | ContentHint::SensitiveData,
            ContentPurpose::Password,
        ),
        Purpose::Terminal => (ContentHint::None, ContentPurpose::Terminal),
    }
}

impl<P: Program + 'static> Dispatch<ZwpTextInputManagerV3, ()> for Runtime<P> {
    fn event(
        _: &mut Self,
        _: &ZwpTextInputManagerV3,
        _: <ZwpTextInputManagerV3 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // The manager has no events.
    }
}

impl<P: Program + 'static> Dispatch<ZwpTextInputV3, ()> for Runtime<P> {
    fn event(
        runtime: &mut Self,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { surface } => {
                runtime.text_input_surface = Some(surface);
                // The field may already want text: tell the compositor on
                // the next pump.
                runtime.text_input_state.left();
            }
            zwp_text_input_v3::Event::Leave { surface } => {
                if runtime.text_input_surface.as_ref() == Some(&surface) {
                    runtime.text_input_surface = None;
                }
                runtime.text_input_state.left();
            }
            zwp_text_input_v3::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => runtime
                .text_input_state
                .preedit(text, cursor_begin, cursor_end),
            zwp_text_input_v3::Event::CommitString { text } => {
                runtime.text_input_state.commit(text);
            }
            zwp_text_input_v3::Event::Done { .. } => {
                let events = runtime.text_input_state.done();
                runtime.queue_input_method(events);
            }
            // Deleting around the cursor needs the text around it, which
            // the toolkit does not report; the keyboard sends Backspace and
            // the like as keys instead (ADR 0009, a later step).
            _ => {}
        }
    }
}

impl<P: Program + 'static> Dispatch<ZwpInputMethodManagerV2, ()> for Runtime<P> {
    fn event(
        _: &mut Self,
        _: &ZwpInputMethodManagerV2,
        _: <ZwpInputMethodManagerV2 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // The manager has no events.
    }
}

impl<P: Program + 'static> Dispatch<ZwpInputMethodV2, ()> for Runtime<P> {
    fn event(
        runtime: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let state = &mut runtime.input_method_state;
        match event {
            zwp_input_method_v2::Event::Activate => state.activate(),
            zwp_input_method_v2::Event::Deactivate => state.deactivate(),
            zwp_input_method_v2::Event::ContentType { hint, purpose } => {
                if let (Ok(hint), Ok(purpose)) = (hint.into_result(), purpose.into_result()) {
                    state.content_type(hint, purpose);
                }
            }
            zwp_input_method_v2::Event::Done => {
                if let Some(field) = state.done() {
                    runtime.program.text_field(field);
                    if field.is_some() {
                        runtime.show_keyboard(qh);
                    } else {
                        runtime.hide_keyboard();
                    }
                    runtime.mark_all_dirty();
                }
            }
            zwp_input_method_v2::Event::Unavailable => {
                // Another input method is running. There must be one only.
                eprintln!("the compositor already has an input method");
                runtime.exit = true;
            }
            // The text around the cursor is never asked for or kept
            // (ADR 0009), and the reason it changed does not matter.
            _ => {}
        }
    }
}

delegate_registry!(@<P: Program + 'static> Runtime<P>);
delegate_dispatch2!(@<P: Program + 'static> Runtime<P>);

#[cfg(test)]
mod tests {
    use iced_core::{Length, Point, widget::operation::scrollable::AbsoluteOffset};
    use iced_widget::{Column, Space, button, container, scrollable, text};

    use iced_core::{
        Size,
        input_method::{InputMethod, Purpose},
    };
    use iced_runtime::{UserInterface, user_interface::Cache};
    use smithay_client_toolkit::seat::keyboard::Keysym;
    use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
        ContentHint, ContentPurpose,
    };

    use super::{Element, Key, drag, feed, renderer, tap};
    use crate::keys::{self, Press};

    #[derive(Debug, Clone, PartialEq)]
    enum Message {
        Pressed,
        Scrolled(AbsoluteOffset),
        Typed(String),
    }

    const SIZE: (u32, u32) = (200, 200);

    /// A 100 by 100 button in the top-left corner of the screen.
    fn one_button<'a>() -> Element<'a, Message> {
        container(
            button(text("Go"))
                .width(100)
                .height(100)
                .on_press(Message::Pressed),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    #[test]
    fn a_tap_presses_a_button() {
        let mut renderer = renderer();
        let messages = feed(
            &mut renderer,
            one_button(),
            SIZE,
            &tap(Point::new(50.0, 50.0)),
        );
        assert_eq!(messages, vec![Message::Pressed]);
    }

    #[test]
    fn a_tap_beside_a_button_does_nothing() {
        let mut renderer = renderer();
        let messages = feed(
            &mut renderer,
            one_button(),
            SIZE,
            &tap(Point::new(150.0, 150.0)),
        );
        assert!(messages.is_empty());
    }

    #[test]
    fn sliding_off_a_button_before_lifting_does_not_press_it() {
        let mut renderer = renderer();
        let input = drag(Point::new(50.0, 50.0), Point::new(150.0, 150.0), 4);
        let messages = feed(&mut renderer, one_button(), SIZE, &input);
        assert!(messages.is_empty());
    }

    #[test]
    fn a_lost_finger_does_not_press_a_button() {
        let mut renderer = renderer();
        let mut input = tap(Point::new(50.0, 50.0));
        // Replace the lift with a loss, as when the session locks mid-tap.
        let (
            iced_core::Event::Touch(iced_core::touch::Event::FingerLifted { id, position }),
            cursor,
        ) = input[1]
        else {
            panic!("a tap ends with a lift");
        };
        input[1] = (
            iced_core::Event::Touch(iced_core::touch::Event::FingerLost { id, position }),
            cursor,
        );
        input.extend([(
            iced_core::Event::Touch(iced_core::touch::Event::FingerLifted { id, position }),
            cursor,
        )]);
        let messages = feed(&mut renderer, one_button(), SIZE, &input);
        assert!(messages.is_empty(), "{messages:?}");
    }

    #[test]
    fn dragging_a_finger_up_scrolls_a_list_down() {
        let long_list = Column::with_children((0..20).map(|_| Space::new().height(50).into()));
        let list: Element<'_, Message> = scrollable(long_list)
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset()))
            .into();
        let mut renderer = renderer();
        let input = drag(Point::new(100.0, 150.0), Point::new(100.0, 50.0), 5);
        let messages = feed(&mut renderer, list, SIZE, &input);
        let Some(Message::Scrolled(offset)) = messages.last() else {
            panic!("the list did not scroll: {messages:?}");
        };
        assert!((offset.y - 100.0).abs() < 1.0, "scrolled to {offset:?}");
    }

    /// A text field filling the screen, which sends what it holds.
    fn one_field(value: &str) -> Element<'_, Message> {
        crate::widget::text_field(crate::Direction::Ltr, "", value)
            .on_input(Message::Typed)
            .width(Length::Fill)
            .into()
    }

    fn key(raw_code: u32, keysym: Keysym, utf8: &str) -> super::Input {
        let event = keys::key_event(
            Press::Down,
            raw_code,
            keysym,
            Some(utf8),
            iced_core::keyboard::Modifiers::empty(),
        );
        (
            iced_core::Event::Keyboard(event),
            iced_core::mouse::Cursor::Unavailable,
        )
    }

    #[test]
    fn a_tapped_text_field_takes_hebrew_and_english_keys() {
        let mut renderer = renderer();
        let mut input = tap(Point::new(50.0, 10.0));
        // Shin on the Israeli layout, then the letter a, then Backspace.
        input.push(key(30, Keysym::hebrew_shin, "ש"));
        input.push(key(30, Keysym::a, "a"));
        input.push(key(14, Keysym::BackSpace, "\u{8}"));
        let messages = feed(&mut renderer, one_field(""), SIZE, &input);
        assert_eq!(
            messages,
            vec![
                Message::Typed("ש".into()),
                Message::Typed("שa".into()),
                Message::Typed("ש".into()),
            ]
        );
    }

    fn ctrl(raw_code: u32, keysym: Keysym) -> super::Input {
        let event = keys::key_event(
            Press::Down,
            raw_code,
            keysym,
            None,
            keys::modifiers(true, false, false, false),
        );
        (
            iced_core::Event::Keyboard(event),
            iced_core::mouse::Cursor::Unavailable,
        )
    }

    #[test]
    fn cut_text_can_be_pasted_back() {
        let mut renderer = renderer();
        let mut input = tap(Point::new(50.0, 10.0));
        input.push(key(30, Keysym::hebrew_shin, "ש"));
        // Ctrl+A, Ctrl+X, Ctrl+V, on the Hebrew layout. Fields learn that
        // Ctrl is held from the modifier event, as the runtime sends it.
        input.push((
            iced_core::Event::Keyboard(iced_core::keyboard::Event::ModifiersChanged(
                keys::modifiers(true, false, false, false),
            )),
            iced_core::mouse::Cursor::Unavailable,
        ));
        input.push(ctrl(30, Keysym::hebrew_shin));
        input.push(ctrl(45, Keysym::hebrew_samekh));
        input.push(ctrl(47, Keysym::hebrew_he));
        let messages = feed(&mut renderer, one_field(""), SIZE, &input);
        assert_eq!(
            messages,
            vec![
                Message::Typed("ש".into()),
                Message::Typed(String::new()),
                Message::Typed("ש".into()),
            ]
        );
    }

    #[test]
    fn text_from_the_on_screen_keyboard_reaches_a_tapped_field() {
        let mut renderer = renderer();
        let mut text_input = crate::text_input::TextInput::default();
        text_input.commit(Some("שלום".into()));
        let mut input = tap(Point::new(50.0, 10.0));
        input.extend(text_input.done().into_iter().map(|event| {
            (
                iced_core::Event::InputMethod(event),
                iced_core::mouse::Cursor::Unavailable,
            )
        }));
        let messages = feed(&mut renderer, one_field(""), SIZE, &input);
        assert_eq!(messages, vec![Message::Typed("שלום".into())]);
    }

    /// Taps a field and draws the screen, returning what it asks of the
    /// on-screen keyboard.
    fn request_after_tapping(field: Element<'_, Message>) -> InputMethod {
        let mut renderer = renderer();
        let mut interface = UserInterface::build(
            field,
            Size::new(SIZE.0 as f32, SIZE.1 as f32),
            Cache::default(),
            &mut renderer,
        );
        let mut messages = Vec::new();
        super::apply(
            &mut interface,
            &mut renderer,
            &mut super::Clipboard::default(),
            &tap(Point::new(50.0, 10.0)),
            &mut messages,
        );
        super::draw(
            &mut interface,
            &mut renderer,
            &super::theme(),
            iced_core::mouse::Cursor::Unavailable,
        )
    }

    #[test]
    fn a_focused_field_asks_for_the_keyboard_and_a_password_says_so() {
        let InputMethod::Enabled { purpose, .. } = request_after_tapping(one_field("")) else {
            panic!("a focused field wants text");
        };
        assert_eq!(purpose, Purpose::Normal);
        let secret: Element<'_, Message> = iced_widget::text_input("", "")
            .on_input(Message::Typed)
            .secure(true)
            .into();
        let InputMethod::Enabled { purpose, .. } = request_after_tapping(secret) else {
            panic!("a focused password field wants text");
        };
        assert_eq!(purpose, Purpose::Secure);
    }

    #[test]
    fn an_unfocused_field_does_not_ask_for_the_keyboard() {
        let mut renderer = renderer();
        let mut interface = UserInterface::build(
            one_field(""),
            Size::new(SIZE.0 as f32, SIZE.1 as f32),
            Cache::default(),
            &mut renderer,
        );
        let request = super::draw(
            &mut interface,
            &mut renderer,
            &super::theme(),
            iced_core::mouse::Cursor::Unavailable,
        );
        assert_eq!(request, InputMethod::Disabled);
    }

    #[test]
    fn password_fields_are_marked_hidden_and_sensitive() {
        let (hint, purpose) = super::content_type(Purpose::Secure);
        assert_eq!(purpose, ContentPurpose::Password);
        assert!(hint.contains(ContentHint::SensitiveData | ContentHint::HiddenText));
    }

    #[test]
    fn keys_do_nothing_before_the_field_is_tapped() {
        let mut renderer = renderer();
        let input = [key(30, Keysym::a, "a")];
        let messages = feed(&mut renderer, one_field(""), SIZE, &input);
        assert!(messages.is_empty(), "{messages:?}");
    }

    #[test]
    fn a_minute_tick_wakes_just_after_the_next_minute() {
        use super::Tick;
        use std::time::Duration;

        let at = |seconds: u64, millis: u64| Duration::from_millis(seconds * 1000 + millis);
        // 12:00:00.000 to 12:00:59.999 all wake just after 12:01.
        let noon = 12 * 60 * 60;
        assert_eq!(Tick::EachMinute.wait(at(noon, 0)), at(60, 20));
        assert_eq!(Tick::EachMinute.wait(at(noon + 45, 500)), at(14, 520));
        assert_eq!(Tick::EachMinute.wait(at(noon + 59, 999)), at(0, 21));
        assert_eq!(
            Tick::Every(Duration::from_secs(1)).wait(at(noon + 45, 500)),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn keypad_keys() {
        assert_eq!(Key::from_keysym(0x30), Some(Key::Digit(0)));
        assert_eq!(Key::from_keysym(0x39), Some(Key::Digit(9)));
        assert_eq!(Key::from_keysym(0xffb7), Some(Key::Digit(7)));
        assert_eq!(Key::from_keysym(0xff08), Some(Key::Backspace));
        assert_eq!(Key::from_keysym(0xff0d), Some(Key::Enter));
        assert_eq!(Key::from_keysym(0xff8d), Some(Key::Enter));
        assert_eq!(Key::from_keysym(0x61), None, "the letter a");
        assert_eq!(Key::from_keysym(0x3a), None, "a colon");
    }
}
