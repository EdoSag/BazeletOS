//! What the home screen knows and how it reacts, apart from drawing.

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
}

/// What the shell must do after a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing outside the model.
    None,
    /// Ask the compositor to lock the session.
    Lock,
    /// Start an app.
    Launch(App),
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
}

impl Model {
    /// A home screen with these apps.
    pub fn new(locale: Locale, apps: Vec<App>) -> Self {
        Self {
            locale,
            apps,
            launch_failed: false,
        }
    }

    /// Applies a message and says what to do next.
    pub fn update(&mut self, message: Message) -> Effect {
        match message {
            Message::SwitchLanguage => {
                self.locale = self.locale.next();
                Effect::None
            }
            Message::Lock => {
                self.launch_failed = false;
                Effect::Lock
            }
            // While the session is locked the compositor gives the home
            // screen no input, so a launch cannot happen then.
            Message::Launch(index) => match self.apps.get(index) {
                Some(app) => Effect::Launch(app.clone()),
                None => Effect::None,
            },
        }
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
        assert_eq!(model.update(Message::Lock), Effect::Lock);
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
}
