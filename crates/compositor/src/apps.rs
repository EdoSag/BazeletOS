//! The open apps, and which one is on screen.
//!
//! Like on a phone, at most one app is shown at a time and the others keep
//! running out of sight. Going home hides the shown app; nothing is closed
//! unless the user closes it. Kept free of Wayland types so it can be tested.

use control::AppId;

/// One open app.
#[derive(Debug, Clone)]
struct Entry<W> {
    id: AppId,
    window: W,
}

/// The open apps, most recently used first.
#[derive(Debug)]
pub struct Apps<W> {
    entries: Vec<Entry<W>>,
    shown: Option<AppId>,
    next_id: AppId,
}

impl<W> Default for Apps<W> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            shown: None,
            next_id: 1,
        }
    }
}

impl<W: PartialEq> Apps<W> {
    /// A new app opened. It is shown at once, as when it is launched.
    pub fn add(&mut self, window: W) -> AppId {
        let id = self.next_id;
        // IDs are not reused. Four billion windows is far beyond a session.
        self.next_id = self.next_id.saturating_add(1);
        self.entries.insert(0, Entry { id, window });
        self.shown = Some(id);
        id
    }

    /// An app's window went away. If it was on screen, the home screen is
    /// shown instead of another app, so closing an app never brings up one
    /// the user did not ask for.
    pub fn remove(&mut self, window: &W) -> Option<AppId> {
        let index = self.entries.iter().position(|e| &e.window == window)?;
        let id = self.entries.remove(index).id;
        if self.shown == Some(id) {
            self.shown = None;
        }
        Some(id)
    }

    /// Hides the shown app and shows the home screen.
    pub fn go_home(&mut self) {
        self.shown = None;
    }

    /// Shows an app and moves it to the front of the list. Returns `false`,
    /// and changes nothing, if there is no such app.
    pub fn show(&mut self, id: AppId) -> bool {
        let Some(index) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let entry = self.entries.remove(index);
        self.entries.insert(0, entry);
        self.shown = Some(id);
        true
    }

    /// The app on screen, if any.
    pub fn shown(&self) -> Option<&W> {
        let id = self.shown?;
        self.window(id)
    }

    /// The window of an app.
    pub fn window(&self, id: AppId) -> Option<&W> {
        self.entries.iter().find(|e| e.id == id).map(|e| &e.window)
    }

    /// Every open app, most recently used first, and whether it is shown.
    pub fn list(&self) -> impl Iterator<Item = (AppId, &W, bool)> {
        self.entries
            .iter()
            .map(|e| (e.id, &e.window, self.shown == Some(e.id)))
    }

    /// Every open app's window.
    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.entries.iter().map(|e| &e.window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(apps: &Apps<&str>) -> Vec<(AppId, bool)> {
        apps.list().map(|(id, _, shown)| (id, shown)).collect()
    }

    #[test]
    fn a_new_app_is_shown_and_first() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        let b = apps.add("b");
        assert_ne!(a, b);
        assert_eq!(apps.shown(), Some(&"b"));
        assert_eq!(ids(&apps), vec![(b, true), (a, false)]);
    }

    #[test]
    fn going_home_keeps_every_app() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        apps.go_home();
        assert_eq!(apps.shown(), None);
        assert_eq!(ids(&apps), vec![(a, false)]);
    }

    #[test]
    fn showing_an_app_moves_it_to_the_front() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        let b = apps.add("b");
        apps.go_home();
        assert!(apps.show(a));
        assert_eq!(apps.shown(), Some(&"a"));
        assert_eq!(ids(&apps), vec![(a, true), (b, false)]);
    }

    #[test]
    fn showing_an_unknown_app_changes_nothing() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        assert!(!apps.show(a + 100));
        assert_eq!(apps.shown(), Some(&"a"));
    }

    #[test]
    fn closing_the_shown_app_goes_home_not_to_another_app() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        let b = apps.add("b");
        assert_eq!(apps.remove(&"b"), Some(b));
        assert_eq!(apps.shown(), None);
        assert_eq!(ids(&apps), vec![(a, false)]);
    }

    #[test]
    fn closing_a_hidden_app_leaves_the_shown_one() {
        let mut apps = Apps::default();
        apps.add("a");
        apps.add("b");
        apps.remove(&"a");
        assert_eq!(apps.shown(), Some(&"b"));
        assert_eq!(apps.remove(&"a"), None, "already gone");
    }

    #[test]
    fn ids_are_not_reused() {
        let mut apps = Apps::default();
        let a = apps.add("a");
        apps.remove(&"a");
        let b = apps.add("a");
        assert_ne!(a, b);
    }
}
