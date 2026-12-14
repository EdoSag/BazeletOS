//! Input from the backend, routed to the right surface.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, ButtonState, Event, InputBackend, InputEvent, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent, TouchEvent,
    },
    input::{
        keyboard::{FilterResult, Keycode, Keysym},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
};

use control::EditKey;
use smithay::wayland::text_input::TextInputSeat;

use crate::state::State;

/// Something the compositor does itself instead of passing a key on.
enum Shortcut {
    /// Close the app on top: Ctrl+Alt+Backspace.
    CloseApp,
}

/// The point in `area` closest to `point`.
fn keep_inside(point: Point<f64, Logical>, area: Rectangle<f64, Logical>) -> Point<f64, Logical> {
    (
        point.x.clamp(area.loc.x, area.loc.x + area.size.w - 1.0),
        point.y.clamp(area.loc.y, area.loc.y + area.size.h - 1.0),
    )
        .into()
}

impl State {
    /// Handles one input event from the backend.
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        // The cursor may move, and the screen backend draws it.
        self.queue_redraw();
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotionAbsolute { event } => {
                if let Some(location) = self.screen_location::<I, _>(&event) {
                    self.pointer_moved(location, event.time_msec());
                }
            }
            // A mouse that reports how far it moved, not where it is.
            InputEvent::PointerMotion { event } => {
                if let Some(location) = self.moved_by(event.delta()) {
                    self.pointer_moved(location, event.time_msec());
                }
            }
            InputEvent::PointerButton { event } => {
                if let Some(mouse) = &mut self.mouse_as_finger {
                    let pressed = event.state() == ButtonState::Pressed;
                    if let Some(finger) = mouse.button(event.button_code(), pressed) {
                        self.mouse_finger(finger, event.time_msec());
                    }
                    return;
                }
                let Some(pointer) = self.seat.get_pointer() else {
                    return;
                };
                if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                    // A window may have opened or closed under a pointer that
                    // did not move, so look again at what is under it. The
                    // click must go to the surface the user can see.
                    self.refresh_pointer_focus();
                    let location = pointer.current_location();
                    self.raise_window_at(location);
                }
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event } => {
                let Some(pointer) = self.seat.get_pointer() else {
                    return;
                };
                let mut frame = AxisFrame::new(event.time_msec()).source(event.source());
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let discrete = event.amount_v120(axis);
                    let amount = event
                        .amount(axis)
                        .unwrap_or_else(|| discrete.unwrap_or(0.0) * 15.0 / 120.0);
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                        if let Some(discrete) = discrete {
                            frame = frame.v120(axis, discrete as i32);
                        }
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            InputEvent::TouchDown { event } => {
                if let Some(location) = self.touch_location::<I, _>(&event) {
                    self.touch_down(event.slot(), location, event.time_msec());
                    self.winit_touch_frame();
                }
            }
            InputEvent::TouchMotion { event } => {
                if let Some(location) = self.touch_location::<I, _>(&event) {
                    self.touch_motion(event.slot(), location, event.time_msec());
                    self.winit_touch_frame();
                }
            }
            InputEvent::TouchUp { event } => {
                self.touch_up(event.slot(), event.time_msec());
                self.winit_touch_frame();
            }
            InputEvent::TouchCancel { .. } => self.cancel_touches(),
            InputEvent::TouchFrame { .. } => self.touch_frame(),
            _ => {}
        }
    }

    /// The mouse is now at `location` on the screen.
    fn pointer_moved(&mut self, location: Point<f64, Logical>, time: u32) {
        self.cursor = Some(location);
        if let Some(mouse) = &mut self.mouse_as_finger {
            if let Some(finger) = mouse.moved(location) {
                self.mouse_finger(finger, time);
            }
            return;
        }
        let under = self.surface_under(location);
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    /// Where the mouse is after moving by `delta`, kept on the screen. It
    /// starts in the middle.
    fn moved_by(&self, delta: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        let output = self.output()?;
        let screen = self.space.output_geometry(&output)?.to_f64();
        let from = self.cursor.unwrap_or_else(|| {
            (
                screen.loc.x + screen.size.w / 2.0,
                screen.loc.y + screen.size.h / 2.0,
            )
                .into()
        });
        Some(keep_inside(from + delta, screen))
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let locked = self.session.is_locked();
        let pressed = event.state() == KeyState::Pressed;
        let shortcut = keyboard.input(
            self,
            event.key_code(),
            event.state(),
            SERIAL_COUNTER.next_serial(),
            Event::time_msec(&event),
            |_, modifiers, key| {
                // No shortcut works while the session is locked.
                if !locked
                    && pressed
                    && modifiers.ctrl
                    && modifiers.alt
                    && key.modified_sym() == Keysym::BackSpace
                {
                    FilterResult::Intercept(Shortcut::CloseApp)
                } else {
                    FilterResult::Forward
                }
            },
        );
        match shortcut {
            Some(Shortcut::CloseApp) => self.close_top_window(),
            None => {}
        }
    }

    /// Presses and releases a key for the on-screen keyboard, in the app
    /// with the text field it types into.
    ///
    /// Refused while the session is locked, when no app has the keyboard,
    /// when no text field is active, and while the same key is held down on
    /// a hardware keyboard. The key goes straight to the app: compositor
    /// shortcuts are not run by it (ADR 0009).
    pub fn press_for_keyboard(&mut self, key: EditKey) -> bool {
        if self.session.is_locked() {
            tracing::warn!("the keyboard asked for a key while locked; refused");
            return false;
        }
        let Some(keyboard) = self.seat.get_keyboard() else {
            return false;
        };
        if keyboard.current_focus().is_none() {
            return false;
        }
        let mut field_active = false;
        self.seat
            .text_input()
            .with_active_text_input(|_, _| field_active = true);
        if !field_active {
            return false;
        }
        // xkb numbers keys 8 above the Linux input event codes.
        let code = Keycode::new(key.evdev_code() + 8);
        if keyboard.pressed_keys().contains(&code) {
            return false;
        }
        let time = self.start_time.elapsed().as_millis() as u32;
        for state in [KeyState::Pressed, KeyState::Released] {
            keyboard.input::<(), _>(
                self,
                code,
                state,
                SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Forward,
            );
        }
        true
    }

    /// Where an absolute position from the backend is on the screen.
    fn screen_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>> {
        let output = self.output()?;
        let geometry = self.space.output_geometry(&output)?;
        Some(event.position_transformed(geometry.size) + geometry.loc.to_f64())
    }

    /// Where a touch from the backend is on the screen.
    ///
    /// Smithay 0.7's winit backend divides both touch coordinates by the
    /// window's width, not x by the width and y by the height as it does for
    /// the mouse. So for that backend y is scaled back by the width too.
    fn touch_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>> {
        if !self.winit_touch {
            return self.screen_location::<I, _>(event);
        }
        let output = self.output()?;
        let geometry = self.space.output_geometry(&output)?;
        let width = geometry.size.w;
        let on_output: Point<f64, Logical> =
            (event.x_transformed(width), event.y_transformed(width)).into();
        Some(on_output + geometry.loc.to_f64())
    }

    /// Smithay 0.7's winit backend never sends touch frame events, and
    /// clients wait for a frame before acting on touch. So for that backend
    /// every touch event is its own frame.
    fn winit_touch_frame(&mut self) {
        if self.winit_touch {
            self.touch_frame();
        }
    }

    /// Brings the clicked or touched app to the top and gives it the
    /// keyboard.
    pub fn raise_window_at(&mut self, location: Point<f64, Logical>) {
        if self.session.is_locked() {
            return;
        }
        if let Some((window, _)) = self.space.element_under(location) {
            let window = window.clone();
            self.space.raise_element(&window, true);
            for window in self.space.elements() {
                if let Some(toplevel) = window.toplevel() {
                    toplevel.send_pending_configure();
                }
            }
        }
        self.refresh_focus();
    }

    /// Gives the pointer to whatever is under it now, under the current
    /// rules. Called when what is on screen changed without the pointer
    /// moving: on lock and unlock, when a window closes, and before a click.
    pub fn refresh_pointer_focus(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let location = pointer.current_location();
        let under = self.surface_under(location);
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time: self.start_time.elapsed().as_millis() as u32,
            },
        );
        pointer.frame(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_stays_on_the_screen() {
        let screen = Rectangle::new((0.0, 0.0).into(), (400.0, 800.0).into());
        let inside = |x: f64, y: f64| keep_inside((x, y).into(), screen);
        assert_eq!(inside(10.0, 20.0), (10.0, 20.0).into());
        assert_eq!(inside(-5.0, 900.0), (0.0, 799.0).into());
        assert_eq!(inside(400.0, -1.0), (399.0, 0.0).into());
    }
}
