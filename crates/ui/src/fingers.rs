//! Keeps track of the fingers on the screen and turns `wl_touch` events
//! into the toolkit's touch events.
//!
//! `wl_touch` names the surface only when a finger goes down; later moves
//! and the lift carry just the finger's ID, and a lift carries no position.
//! This remembers both, so every toolkit event goes to the right screen
//! with a position. Kept apart from the Wayland code so it can be tested.

use iced_core::{Point, touch};

/// One finger on the screen.
#[derive(Debug, Clone)]
struct Touching<S> {
    id: i32,
    surface: S,
    position: Point,
}

/// The fingers on the screen right now. `S` names a surface.
#[derive(Debug)]
pub(crate) struct Fingers<S> {
    down: Vec<Touching<S>>,
}

impl<S> Default for Fingers<S> {
    fn default() -> Self {
        Self { down: Vec::new() }
    }
}

/// A toolkit event, the surface it is for, and where the finger is.
pub(crate) type Routed<S> = (S, touch::Event, Point);

fn finger(id: i32) -> touch::Finger {
    // IDs are only unique while the finger is down, which is all the
    // toolkit needs. The sign bit is kept so -1 and 1 stay different.
    touch::Finger(u64::from(id as u32))
}

impl<S: Clone> Fingers<S> {
    /// A finger touched `surface`. If the compositor reuses the ID of a
    /// finger that was never lifted, the old one is forgotten.
    pub(crate) fn down(&mut self, id: i32, surface: S, position: Point) -> Routed<S> {
        self.down.retain(|touching| touching.id != id);
        self.down.push(Touching {
            id,
            surface: surface.clone(),
            position,
        });
        (
            surface,
            touch::Event::FingerPressed {
                id: finger(id),
                position,
            },
            position,
        )
    }

    /// A finger moved. Unknown fingers are ignored.
    pub(crate) fn motion(&mut self, id: i32, position: Point) -> Option<Routed<S>> {
        let touching = self.down.iter_mut().find(|touching| touching.id == id)?;
        touching.position = position;
        Some((
            touching.surface.clone(),
            touch::Event::FingerMoved {
                id: finger(id),
                position,
            },
            position,
        ))
    }

    /// A finger left the screen where it last was.
    pub(crate) fn up(&mut self, id: i32) -> Option<Routed<S>> {
        let index = self.down.iter().position(|touching| touching.id == id)?;
        let touching = self.down.remove(index);
        Some((
            touching.surface,
            touch::Event::FingerLifted {
                id: finger(id),
                position: touching.position,
            },
            touching.position,
        ))
    }

    /// The compositor took every finger away, for example because the
    /// session locked. Nothing that was pressed may now be activated.
    pub(crate) fn cancel(&mut self) -> Vec<Routed<S>> {
        self.down
            .drain(..)
            .map(|touching| {
                (
                    touching.surface,
                    touch::Event::FingerLost {
                        id: finger(touching.id),
                        position: touching.position,
                    },
                    touching.position,
                )
            })
            .collect()
    }

    /// Whether a finger is still on this surface.
    pub(crate) fn any_on(&self, surface: &S) -> bool
    where
        S: PartialEq,
    {
        self.down
            .iter()
            .any(|touching| &touching.surface == surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_tap_goes_to_the_touched_surface_and_lifts_where_it_was() {
        let mut fingers = Fingers::default();
        let (surface, event, _) = fingers.down(3, "lock", at(10.0, 20.0));
        assert_eq!(surface, "lock");
        assert_eq!(
            event,
            touch::Event::FingerPressed {
                id: touch::Finger(3),
                position: at(10.0, 20.0)
            }
        );
        let (surface, event, position) = fingers.up(3).expect("the finger is known");
        assert_eq!(surface, "lock");
        assert_eq!(position, at(10.0, 20.0));
        assert!(matches!(event, touch::Event::FingerLifted { .. }));
        assert!(!fingers.any_on(&"lock"));
    }

    #[test]
    fn a_drag_stays_with_the_first_surface_and_lifts_at_its_end() {
        let mut fingers = Fingers::default();
        fingers.down(0, "home", at(0.0, 0.0));
        let (surface, _, position) = fingers.motion(0, at(0.0, 50.0)).expect("known");
        assert_eq!((surface, position), ("home", at(0.0, 50.0)));
        let (_, event, _) = fingers.up(0).expect("known");
        assert_eq!(
            event,
            touch::Event::FingerLifted {
                id: touch::Finger(0),
                position: at(0.0, 50.0)
            }
        );
    }

    #[test]
    fn two_fingers_are_kept_apart() {
        let mut fingers = Fingers::default();
        fingers.down(1, "a", at(1.0, 1.0));
        fingers.down(2, "b", at(2.0, 2.0));
        assert_eq!(fingers.motion(2, at(5.0, 5.0)).map(|r| r.0), Some("b"));
        assert_eq!(fingers.up(1).map(|r| r.2), Some(at(1.0, 1.0)));
        assert!(fingers.any_on(&"b"));
        assert!(!fingers.any_on(&"a"));
    }

    #[test]
    fn unknown_fingers_are_ignored() {
        let mut fingers: Fingers<&str> = Fingers::default();
        assert!(fingers.motion(7, at(1.0, 1.0)).is_none());
        assert!(fingers.up(7).is_none());
    }

    #[test]
    fn cancel_loses_every_finger() {
        let mut fingers = Fingers::default();
        fingers.down(1, "a", at(1.0, 1.0));
        fingers.down(2, "b", at(2.0, 2.0));
        let lost = fingers.cancel();
        assert_eq!(lost.len(), 2);
        assert!(
            lost.iter()
                .all(|(_, event, _)| matches!(event, touch::Event::FingerLost { .. }))
        );
        assert!(fingers.up(1).is_none(), "a lift after cancel does nothing");
    }

    #[test]
    fn a_reused_id_replaces_the_old_finger() {
        let mut fingers = Fingers::default();
        fingers.down(1, "a", at(1.0, 1.0));
        fingers.down(1, "b", at(2.0, 2.0));
        assert_eq!(fingers.up(1).map(|r| r.0), Some("b"));
        assert!(fingers.up(1).is_none());
    }

    #[test]
    fn negative_ids_do_not_collide_with_positive_ones() {
        assert_ne!(finger(-1), finger(1));
    }
}
