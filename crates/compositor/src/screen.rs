//! The screen backend: the compositor owns a real screen.
//!
//! This is how the system runs on a phone or in a virtual machine, with no
//! desktop under it. The screen is driven through the kernel's display
//! interface (DRM/KMS), input comes from libinput, and the right to open
//! those devices comes from the seat service (seatd or logind) through
//! libseat, so the compositor does not run as root.
//!
//! Kept small on purpose. One graphics card, the first connected screen, in
//! its preferred mode. Not handled yet: screens plugged in or removed while
//! running, more than one screen, rotation, scaling, and buffers shared with
//! apps without a copy (linux-dmabuf).
//!
//! A frame is drawn only when something asked for one (see
//! `State::queue_redraw`), so an idle phone does no drawing and the event
//! loop sleeps.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmEvent,
            compositor::{DrmCompositor, FrameFlags},
            exporter::gbm::GbmFramebufferExporter,
        },
        egl::{EGLContext, EGLDisplay},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::{
                Id, Kind, render_elements,
                solid::SolidColorRenderElement,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
            gles::GlesRenderer,
            utils::CommitCounter,
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{all_gpus, primary_gpu},
    },
    desktop::{layer_map_for_output, space::SpaceRenderElements, space::space_render_elements},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            LoopHandle,
            ping::make_ping,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{Device as _, ModeTypeFlags, connector, crtc},
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Physical, Point, Rectangle, Transform},
};

use crate::{Loop, backend::send_frame_callbacks, state::State};

/// What is shown where nothing is drawn, and while the session is locked
/// without a lock screen.
const BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// After a frame that changed nothing, how long clients wait for their
/// frame callbacks: about one refresh of the screen. Without the wait, a
/// client that asks for frames and draws nothing would make the compositor
/// spin.
const EMPTY_FRAME: Duration = Duration::from_millis(16);
/// The mouse cursor: a white square with a black edge, in pixels.
const CURSOR_SIZE: i32 = 10;
const CURSOR_EDGE: i32 = 2;
/// The pixel formats tried for the screen, best first.
const FORMATS: [Fourcc; 2] = [Fourcc::Argb8888, Fourcc::Xrgb8888];

render_elements! {
    /// Everything that can be part of a frame.
    Element<=GlesRenderer>;
    /// A surface of the lock screen.
    Lock = WaylandSurfaceRenderElement<GlesRenderer>,
    /// Apps and the shell.
    Space = SpaceRenderElements<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>,
    /// The mouse cursor.
    Cursor = SolidColorRenderElement,
}

type Compositor =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

/// The screen and what draws on it.
struct Screen {
    session: LibSeatSession,
    input: Libinput,
    device: DrmDevice,
    compositor: Compositor,
    renderer: GlesRenderer,
    output: Output,
    /// A frame was handed to the screen and is not shown yet.
    waiting_for_flip: bool,
    /// Something asked for a frame while one was on its way.
    redraw_pending: bool,
    /// Clients get their frame callbacks soon, after a frame that changed
    /// nothing.
    callbacks_due: bool,
    /// The two squares the cursor is made of.
    cursor_ids: (Id, Id),
}

/// Takes the screen and the input devices, creates the output and starts
/// drawing.
pub fn init(
    handle: &LoopHandle<'static, Loop>,
    state: &mut State,
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut session, session_events) = LibSeatSession::new()
        .map_err(|error| format!("no seat: {error}. Is seatd or logind running?"))?;
    let seat = session.seat();

    let card = graphics_card(&seat)?;
    tracing::info!(card = %card.display(), "using the screen");
    let fd = session.open(
        &card,
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
    )?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (mut device, device_events) = DrmDevice::new(fd.clone(), true)?;
    let gbm = GbmDevice::new(fd)?;

    // SAFETY: `gbm` is a valid GBM device made just above, and it is kept
    // alive by the allocator and the exporter for as long as the display.
    #[allow(unsafe_code)]
    let egl = unsafe { EGLDisplay::new(gbm.clone()) }?;
    let context = EGLContext::new(&egl)?;
    // SAFETY: the context was made just above, is used by this renderer
    // only, and only on this thread.
    #[allow(unsafe_code)]
    let renderer = unsafe { GlesRenderer::new(context) }?;

    let (connector, crtc, mode) = pick_screen(&device)?;
    let surface = device.create_surface(crtc, mode, &[connector.handle()])?;

    let (width_mm, height_mm) = connector.size().unwrap_or((0, 0));
    let output = Output::new(
        format!(
            "{}-{}",
            connector.interface().as_str(),
            connector.interface_id()
        ),
        PhysicalProperties {
            size: (width_mm as i32, height_mm as i32).into(),
            subpixel: Subpixel::Unknown,
            make: branding::PRODUCT_NAME.into(),
            model: "Screen".into(),
        },
    );
    let _global = output.create_global::<State>(&state.display_handle);
    let output_mode = Mode::from(mode);
    output.change_current_state(
        Some(output_mode),
        Some(Transform::Normal),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(output_mode);
    state.space.map_output(&output, (0, 0));

    // Everything is drawn into one picture. Handing single surfaces to the
    // display hardware (overlay and cursor planes) saves power on a phone,
    // but it has not been tried on real hardware, so it stays off until it
    // can be.
    let mut planes = surface.planes().clone();
    planes.overlay.clear();
    planes.cursor.clear();

    let compositor = DrmCompositor::new(
        &output,
        surface,
        Some(planes),
        GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        ),
        GbmFramebufferExporter::new(gbm, None),
        FORMATS,
        renderer.egl_context().dmabuf_render_formats().clone(),
        device.cursor_size(),
        None::<GbmDevice<DrmDeviceFd>>,
    )?;

    let mut input =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    input
        .udev_assign_seat(&seat)
        .map_err(|()| "libinput could not use the seat")?;
    handle.insert_source(
        LibinputInputBackend::new(input.clone()),
        |event, _, data| data.state.process_input_event(event),
    )?;

    let screen = Rc::new(RefCell::new(Screen {
        session,
        input,
        device,
        compositor,
        renderer,
        output,
        waiting_for_flip: false,
        redraw_pending: false,
        callbacks_due: false,
        cursor_ids: (Id::new(), Id::new()),
    }));

    {
        let screen_for_vblank = screen.clone();
        let handle_for_vblank = handle.clone();
        handle.insert_source(device_events, move |event, _, data| match event {
            DrmEvent::VBlank(_) => {
                let mut screen = screen_for_vblank.borrow_mut();
                screen.waiting_for_flip = false;
                if let Err(error) = screen.compositor.frame_submitted() {
                    tracing::warn!(%error, "the screen did not confirm a frame");
                }
                screen.frame_shown(&mut data.state);
                let pending = std::mem::take(&mut screen.redraw_pending);
                drop(screen);
                if pending {
                    redraw(&screen_for_vblank, &handle_for_vblank, &mut data.state);
                }
            }
            DrmEvent::Error(error) => tracing::warn!(%error, "the screen reported an error"),
        })?;
    }
    {
        let screen_rc = screen.clone();
        let handle_for_session = handle.clone();
        handle.insert_source(session_events, move |event, _, data| {
            let mut screen = screen_rc.borrow_mut();
            match event {
                // Another session took the screen, or the device sleeps.
                SessionEvent::PauseSession => {
                    screen.input.suspend();
                    screen.device.pause();
                    screen.waiting_for_flip = false;
                }
                SessionEvent::ActivateSession => {
                    if screen.input.resume().is_err() {
                        tracing::warn!("the input devices did not come back");
                    }
                    if let Err(error) = screen.device.activate(true) {
                        tracing::warn!(%error, "the screen did not come back");
                    }
                    screen.compositor.reset_buffers();
                    drop(screen);
                    redraw(&screen_rc, &handle_for_session, &mut data.state);
                }
            }
        })?;
    }

    // Draws whenever something asked for a frame, starting with the first.
    let (ping, wake_up) = make_ping()?;
    {
        let handle_for_ping = handle.clone();
        handle.insert_source(wake_up, move |(), _, data| {
            redraw(&screen, &handle_for_ping, &mut data.state);
        })?;
    }
    state.redraw = Some(ping);
    state.queue_redraw();
    Ok(())
}

/// Draws a frame and hands it to the screen.
///
/// If a frame is still on its way, the new one waits for it. If nothing
/// changed, clients get their frame callbacks a little later instead.
fn redraw(screen: &Rc<RefCell<Screen>>, handle: &LoopHandle<'static, Loop>, state: &mut State) {
    let mut this = screen.borrow_mut();
    if this.draw(state) != Drawn::Nothing || this.callbacks_due {
        return;
    }
    this.callbacks_due = true;
    drop(this);
    let later = screen.clone();
    let inserted = handle.insert_source(Timer::from_duration(EMPTY_FRAME), move |_, _, data| {
        let mut screen = later.borrow_mut();
        screen.callbacks_due = false;
        screen.frame_shown(&mut data.state);
        TimeoutAction::Drop
    });
    if inserted.is_err() {
        let mut this = screen.borrow_mut();
        this.callbacks_due = false;
        this.frame_shown(state);
    }
}

/// What came of an attempt to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// A frame is on its way to the screen.
    Shown,
    /// The screen could not take a frame now; it is drawn later.
    Later,
    /// Nothing on screen changed.
    Nothing,
}

/// The graphics card to use: the one the seat booted with, else any.
fn graphics_card(seat: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(card) = primary_gpu(seat)? {
        return Ok(card);
    }
    all_gpus(seat)?
        .into_iter()
        .next()
        .ok_or_else(|| "no graphics card found".into())
}

/// The first connected screen, a controller that can drive it, and the
/// mode the screen prefers.
fn pick_screen(
    device: &DrmDevice,
) -> Result<
    (
        connector::Info,
        crtc::Handle,
        smithay::reexports::drm::control::Mode,
    ),
    String,
> {
    let resources = device
        .resource_handles()
        .map_err(|error| format!("could not list screens: {error}"))?;
    for handle in resources.connectors() {
        let Ok(info) = device.get_connector(*handle, true) else {
            continue;
        };
        if info.state() != connector::State::Connected {
            continue;
        }
        let Some(mode) = info
            .modes()
            .iter()
            .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| info.modes().first())
            .copied()
        else {
            continue;
        };
        let crtc = info
            .encoders()
            .iter()
            .filter_map(|encoder| device.get_encoder(*encoder).ok())
            .flat_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()))
            .next();
        if let Some(crtc) = crtc {
            return Ok((info, crtc, mode));
        }
    }
    Err("no connected screen found".into())
}

impl Screen {
    /// Draws a frame and hands it to the screen, unless one is still on
    /// its way or the screen is not ours right now. Only the parts that
    /// changed are drawn.
    fn draw(&mut self, state: &mut State) -> Drawn {
        if self.waiting_for_flip {
            // Drawn once the frame on its way is shown.
            self.redraw_pending = true;
            return Drawn::Later;
        }
        if !self.session.is_active() {
            // Drawn in full when the screen comes back.
            return Drawn::Later;
        }
        state.check_lock_holder();

        let elements = self.elements(state);
        let shown = match self.compositor.render_frame(
            &mut self.renderer,
            &elements,
            BACKGROUND,
            FrameFlags::DEFAULT,
        ) {
            Ok(frame) if frame.is_empty => false,
            Ok(_) => match self.compositor.queue_frame(()) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "could not show a frame");
                    false
                }
            },
            Err(error) => {
                tracing::warn!(%error, "could not draw a frame");
                false
            }
        };

        if shown {
            self.waiting_for_flip = true;
            Drawn::Shown
        } else {
            Drawn::Nothing
        }
    }

    /// What is on screen, front to back.
    ///
    /// While the session is locked, the lock screen is the only thing
    /// drawn. Apps and the home screen are not part of the frame at all.
    fn elements(&mut self, state: &State) -> Vec<Element> {
        let mut elements = self.cursor(state);
        if state.session.is_locked() {
            if let Some(surface) = state
                .lock_surface
                .as_ref()
                .filter(|surface| surface.alive())
            {
                elements.extend(
                    render_elements_from_surface_tree(
                        &mut self.renderer,
                        surface.wl_surface(),
                        (0, 0),
                        1.0,
                        1.0,
                        Kind::Unspecified,
                    )
                    .into_iter()
                    .map(Element::Lock),
                );
            }
        } else {
            match space_render_elements(&mut self.renderer, [&state.space], &self.output, 1.0) {
                Ok(space) => elements.extend(space.into_iter().map(Element::Space)),
                Err(_) => tracing::warn!("the screen has no mode"),
            }
        }
        elements
    }

    /// The mouse cursor, if a mouse has moved. No desktop draws one for us
    /// here.
    fn cursor(&self, state: &State) -> Vec<Element> {
        let Some(location) = state.cursor else {
            return Vec::new();
        };
        let at: Point<i32, Physical> = location.to_physical(1.0).to_i32_round();
        let square = |id: &Id, inset: i32, colour: [f32; 4]| {
            Element::Cursor(SolidColorRenderElement::new(
                id.clone(),
                Rectangle::new(
                    (at.x + inset, at.y + inset).into(),
                    (CURSOR_SIZE - 2 * inset, CURSOR_SIZE - 2 * inset).into(),
                ),
                CommitCounter::default(),
                colour,
                Kind::Unspecified,
            ))
        };
        vec![
            square(&self.cursor_ids.0, CURSOR_EDGE, [1.0, 1.0, 1.0, 1.0]),
            square(&self.cursor_ids.1, 0, [0.0, 0.0, 0.0, 1.0]),
        ]
    }

    /// After a frame: lets clients draw the next one and tidies up.
    fn frame_shown(&mut self, state: &mut State) {
        send_frame_callbacks(state, &self.output);
        state.space.refresh();
        state.popups.cleanup();
        layer_map_for_output(&self.output).cleanup();
        let _ = state.display_handle.flush_clients();
    }
}
