//! Touch input: real touch screens, and the mouse acting as a finger.
//!
//! On a phone every tap and swipe is touch. A desktop window gets mouse
//! events instead, so with `--touch` the compositor turns the left mouse
//! button into one finger and hides the mouse from clients. Clients then see
//! a touch screen and nothing else, which is how the lock screen, home
//! screen and apps are tested for touch before there is a phone.

use smithay::{
    backend::input::TouchSlot,
    input::touch::{DownEvent, MotionEvent, UpEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::state::State;

/// The left mouse button, as a Linux input code.
pub const BUTTON_LEFT: u32 = 0x110;

/// What the mouse did, seen as a finger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Finger {
    /// The finger touched the screen here.
    Down(Point<f64, Logical>),
    /// The finger moved while touching the screen.
    Move(Point<f64, Logical>),
    /// The finger left the screen.
    Up,
}

/// Turns mouse movement and the left button into one finger.
#[derive(Debug, Default)]
pub struct MouseAsFinger {
    location: Point<f64, Logical>,
    down: bool,
}

impl MouseAsFinger {
    /// The mouse moved. Only a move with the button held is a finger move.
    pub fn moved(&mut self, location: Point<f64, Logical>) -> Option<Finger> {
        self.location = location;
        self.down.then_some(Finger::Move(location))
    }

    /// A mouse button changed. Other buttons than the left one do nothing,
    /// and a press while already down (or a release while up) is ignored.
    pub fn button(&mut self, code: u32, pressed: bool) -> Option<Finger> {
        if code != BUTTON_LEFT || pressed == self.down {
            return None;
        }
        self.down = pressed;
        Some(if pressed {
            Finger::Down(self.location)
        } else {
            Finger::Up
        })
    }

    /// The touch was cancelled by the compositor, for example because the
    /// session locked. The button must be released before the next touch.
    pub fn cancel(&mut self) {
        self.down = false;
    }
}

/// The slot the mouse finger uses.
fn mouse_slot() -> TouchSlot {
    TouchSlot::from(Some(0))
}

impl State {
    /// Applies what the mouse did as a finger.
    pub fn mouse_finger(&mut self, finger: Finger, time: u32) {
        match finger {
            Finger::Down(location) => self.touch_down(mouse_slot(), location, time),
            Finger::Move(location) => self.touch_motion(mouse_slot(), location, time),
            Finger::Up => self.touch_up(mouse_slot(), time),
        }
        self.touch_frame();
    }

    /// A finger touched the screen. The surface under it gets this finger
    /// until it is lifted, under the same rules as a click: while locked,
    /// only the lock screen can be touched.
    pub fn touch_down(&mut self, slot: TouchSlot, location: Point<f64, Logical>, time: u32) {
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        self.raise_window_at(location);
        let under = self.surface_under(location);
        touch.down(
            self,
            under,
            &DownEvent {
                slot,
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
    }

    /// A finger moved. It stays with the surface it first touched.
    pub fn touch_motion(&mut self, slot: TouchSlot, location: Point<f64, Logical>, time: u32) {
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        let under = self.surface_under(location);
        touch.motion(
            self,
            under,
            &MotionEvent {
                slot,
                location,
                time,
            },
        );
    }

    /// A finger left the screen.
    pub fn touch_up(&mut self, slot: TouchSlot, time: u32) {
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        touch.up(
            self,
            &UpEvent {
                slot,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
    }

    /// Ends a group of touch events that belong together.
    pub fn touch_frame(&mut self) {
        if let Some(touch) = self.seat.get_touch() {
            touch.frame(self);
        }
    }

    /// Takes every finger away from the surface it is on.
    ///
    /// Called when the session locks or unlocks: a finger that went down on
    /// an app must not keep reporting where it moves once the lock screen
    /// is up, and a finger on the lock screen must not land on the home
    /// screen after an unlock.
    pub fn cancel_touches(&mut self) {
        if let Some(touch) = self.seat.get_touch() {
            touch.cancel(self);
        }
        if let Some(mouse) = &mut self.mouse_as_finger {
            mouse.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Point<f64, Logical> {
        (x, y).into()
    }

    #[test]
    fn moving_without_the_button_is_not_a_touch() {
        let mut mouse = MouseAsFinger::default();
        assert_eq!(mouse.moved(at(10.0, 20.0)), None);
    }

    #[test]
    fn press_drag_release_is_one_finger() {
        let mut mouse = MouseAsFinger::default();
        mouse.moved(at(10.0, 20.0));
        assert_eq!(
            mouse.button(BUTTON_LEFT, true),
            Some(Finger::Down(at(10.0, 20.0)))
        );
        assert_eq!(
            mouse.moved(at(15.0, 40.0)),
            Some(Finger::Move(at(15.0, 40.0)))
        );
        assert_eq!(mouse.button(BUTTON_LEFT, false), Some(Finger::Up));
        assert_eq!(mouse.moved(at(30.0, 40.0)), None);
    }

    #[test]
    fn other_buttons_do_nothing() {
        let mut mouse = MouseAsFinger::default();
        assert_eq!(mouse.button(0x111, true), None, "right button");
        assert_eq!(mouse.button(0x112, true), None, "middle button");
        assert_eq!(mouse.moved(at(1.0, 1.0)), None);
    }

    #[test]
    fn repeated_presses_and_stray_releases_are_ignored() {
        let mut mouse = MouseAsFinger::default();
        assert_eq!(mouse.button(BUTTON_LEFT, false), None);
        assert!(mouse.button(BUTTON_LEFT, true).is_some());
        assert_eq!(mouse.button(BUTTON_LEFT, true), None);
    }

    #[test]
    fn a_cancelled_touch_needs_a_new_press() {
        let mut mouse = MouseAsFinger::default();
        mouse.button(BUTTON_LEFT, true);
        mouse.cancel();
        assert_eq!(mouse.moved(at(5.0, 5.0)), None, "no moves after cancel");
        assert_eq!(
            mouse.button(BUTTON_LEFT, false),
            None,
            "the release is stray"
        );
        assert_eq!(
            mouse.button(BUTTON_LEFT, true),
            Some(Finger::Down(at(5.0, 5.0)))
        );
    }
}
