//! What the home screen knows and how it reacts, apart from drawing.

use control::{AppEntry, AppId, ShellRequest};
use i18n::Locale;

use crate::apps::App;

/// Something the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Pressed lock on the home screen.
    Lock,
    /// Pressed the language switch.
    SwitchLanguage,
    /// Pressed the app at this position in the grid.
    Launch(usize),
    /// Pressed Home on the bar.
    Home,
    /// Pressed Open apps on the bar.
    OpenApps,
    /// Picked an open app from the list.
    Switch(AppId),
    /// Pressed Close next to an open app.
    CloseApp(AppId),
}

/// What the shell must do after a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing outside the model.
    None,
    /// Ask the compositor for something.
    Ask(ShellRequest),
    /// Start an app.
    Launch(App),
}

/// What the home screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The grid of apps to start.
    Grid,
    /// The apps that are open, to switch to or close.
    OpenApps,
}

/// The home screen's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The interface language.
    pub locale: Locale,
    /// The apps on the home screen.
    pub apps: Vec<App>,
    /// Whether the last app launch failed.
    pub launch_failed: bool,
    /// What the home screen shows.
    pub screen: Screen,
    /// The open apps, most recently used first, as the compositor last
    /// said.
    pub open: Vec<AppEntry>,
}

impl Model {
    /// A home screen with these apps.
    pub fn new(locale: Locale, apps: Vec<App>) -> Self {
        Self {
            locale,
            apps,
            launch_failed: false,
            screen: Screen::Grid,
            open: Vec::new(),
        }
    }

    /// Applies a message and says what to do next.
    ///
    /// While the session is locked the compositor gives the home screen and
    /// the bar no input, and refuses these requests anyway.
    pub fn update(&mut self, message: Message) -> Effect {
        match message {
            Message::SwitchLanguage => {
                self.locale = self.locale.next();
                Effect::None
            }
            Message::Lock => {
                self.launch_failed = false;
                Effect::Ask(ShellRequest::Lock)
            }
            Message::Launch(index) => match self.apps.get(index) {
                Some(app) => Effect::Launch(app.clone()),
                None => Effect::None,
            },
            Message::Home => {
                self.screen = Screen::Grid;
                Effect::Ask(ShellRequest::Home)
            }
            // The list is on the home screen, so the app in front goes away
            // first. It keeps running.
            Message::OpenApps => {
                self.screen = Screen::OpenApps;
                self.launch_failed = false;
                Effect::Ask(ShellRequest::Home)
            }
            Message::Switch(id) => {
                // Back to the grid, for when the user next comes home.
                self.screen = Screen::Grid;
                Effect::Ask(ShellRequest::Show(id))
            }
            Message::CloseApp(id) => Effect::Ask(ShellRequest::Close(id)),
        }
    }

    /// The compositor sent a new list of open apps.
    pub fn set_open(&mut self, open: Vec<AppEntry>) {
        self.open = open;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use i18n::Text;

    use super::*;

    fn model() -> Model {
        let apps = vec![App {
            name: Text::About,
            program: PathBuf::from("/opt/about"),
        }];
        Model::new(Locale::En, apps)
    }

    #[test]
    fn launch_an_app() {
        let mut model = model();
        assert!(matches!(
            model.update(Message::Launch(0)),
            Effect::Launch(_)
        ));
        assert_eq!(model.update(Message::Launch(7)), Effect::None);
    }

    #[test]
    fn lock_asks_the_compositor() {
        let mut model = model();
        model.launch_failed = true;
        assert_eq!(model.update(Message::Lock), Effect::Ask(ShellRequest::Lock));
        assert!(!model.launch_failed);
    }

    #[test]
    fn the_language_switch() {
        let mut model = model();
        assert_eq!(model.update(Message::SwitchLanguage), Effect::None);
        assert_eq!(model.locale, Locale::He);
        model.update(Message::SwitchLanguage);
        assert_eq!(model.locale, Locale::En);
    }

    #[test]
    fn home_goes_back_to_the_grid() {
        let mut model = model();
        model.screen = Screen::OpenApps;
        assert_eq!(model.update(Message::Home), Effect::Ask(ShellRequest::Home));
        assert_eq!(model.screen, Screen::Grid);
    }

    #[test]
    fn open_apps_shows_the_list_on_the_home_screen() {
        let mut model = model();
        model.launch_failed = true;
        assert_eq!(
            model.update(Message::OpenApps),
            Effect::Ask(ShellRequest::Home)
        );
        assert_eq!(model.screen, Screen::OpenApps);
        assert!(!model.launch_failed);
    }

    #[test]
    fn switching_shows_the_app_and_resets_the_home_screen() {
        let mut model = model();
        model.update(Message::OpenApps);
        assert_eq!(
            model.update(Message::Switch(3)),
            Effect::Ask(ShellRequest::Show(3))
        );
        assert_eq!(model.screen, Screen::Grid);
    }

    #[test]
    fn closing_an_app_keeps_the_list_up() {
        let mut model = model();
        model.update(Message::OpenApps);
        assert_eq!(
            model.update(Message::CloseApp(3)),
            Effect::Ask(ShellRequest::Close(3))
        );
        assert_eq!(model.screen, Screen::OpenApps);
    }
}
