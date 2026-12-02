//! What the home screen knows and how it reacts, apart from drawing.

use control::{AppEntry, AppId, ShellRequest};
use i18n::{Locale, Text};
use services::{
    client::Status,
    network::{Connectivity, Kind, Network},
    power::{Battery, BatteryState},
};

use crate::apps::App;

/// The time of day on the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clock {
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
}

impl Clock {
    /// The time as `14:05`.
    pub fn time(self) -> String {
        format!("{}:{:02}", self.hour, self.minute)
    }
}

/// The most bars a signal can show.
pub const SIGNAL_BARS: u8 = 4;

/// How many of the [`SIGNAL_BARS`] a signal of this strength lights. The
/// steps are the ones NetworkManager's own tools use.
pub const fn signal_bars(percent: u8) -> u8 {
    match percent {
        0..=5 => 0,
        6..=30 => 1,
        31..=55 => 2,
        56..=80 => 3,
        _ => 4,
    }
}

/// At or below this level a battery that is running the phone is low.
pub const LOW_BATTERY: u8 = 15;

/// How the battery is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryLook {
    /// Running the phone, with charge to spare.
    Normal,
    /// Running the phone and nearly empty.
    Low,
    /// Plugged in: charging or full.
    PluggedIn,
}

/// How to draw a battery.
pub const fn battery_look(battery: Battery) -> BatteryLook {
    match battery.state {
        BatteryState::Charging | BatteryState::Full => BatteryLook::PluggedIn,
        BatteryState::Discharging | BatteryState::Unknown => {
            if battery.percent <= LOW_BATTERY {
                BatteryLook::Low
            } else {
                BatteryLook::Normal
            }
        }
    }
}

/// What the status bar says about the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkLine {
    /// The kind of connection, or that there is none.
    pub kind: Text,
    /// Lit signal bars, for a radio connection whose strength is known.
    pub bars: Option<u8>,
    /// Whether to warn that the internet cannot be reached.
    pub no_internet: bool,
}

/// What to say about a network.
pub const fn network_line(network: Network) -> NetworkLine {
    let kind = match network.kind {
        Kind::None => Text::NoNetwork,
        Kind::Wifi => Text::Wifi,
        Kind::Mobile => Text::MobileNetwork,
        Kind::Wired => Text::WiredNetwork,
        Kind::Other => Text::OtherNetwork,
    };
    let connected = !matches!(network.kind, Kind::None);
    NetworkLine {
        kind,
        bars: match (network.kind, network.signal) {
            (Kind::Wifi | Kind::Mobile, Some(percent)) => Some(signal_bars(percent)),
            _ => None,
        },
        // Unknown is not a warning: where nothing checks, it is the
        // normal state.
        no_internet: connected
            && matches!(
                network.connectivity,
                Connectivity::None | Connectivity::Limited
            ),
    }
}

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
    /// The time on the status bar.
    pub clock: Clock,
    /// What the power and network services last said.
    pub status: Status,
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
            clock: Clock::default(),
            status: Status::default(),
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

    #[test]
    fn the_clock_pads_minutes_only() {
        assert_eq!(Clock { hour: 9, minute: 5 }.time(), "9:05");
        assert_eq!(
            Clock {
                hour: 23,
                minute: 59
            }
            .time(),
            "23:59"
        );
    }

    #[test]
    fn signal_bars_rise_with_strength() {
        assert_eq!(signal_bars(0), 0);
        assert_eq!(signal_bars(5), 0);
        assert_eq!(signal_bars(6), 1);
        assert_eq!(signal_bars(31), 2);
        assert_eq!(signal_bars(56), 3);
        assert_eq!(signal_bars(81), 4);
        assert_eq!(signal_bars(100), SIGNAL_BARS);
        assert_eq!(signal_bars(255), SIGNAL_BARS);
    }

    fn battery(percent: u8, state: BatteryState) -> Battery {
        Battery { percent, state }
    }

    #[test]
    fn a_battery_is_low_only_while_it_runs_the_phone() {
        use BatteryState::{Charging, Discharging, Full, Unknown};
        assert_eq!(battery_look(battery(80, Discharging)), BatteryLook::Normal);
        assert_eq!(battery_look(battery(16, Discharging)), BatteryLook::Normal);
        assert_eq!(battery_look(battery(15, Discharging)), BatteryLook::Low);
        assert_eq!(battery_look(battery(3, Unknown)), BatteryLook::Low);
        assert_eq!(battery_look(battery(3, Charging)), BatteryLook::PluggedIn);
        assert_eq!(battery_look(battery(100, Full)), BatteryLook::PluggedIn);
    }

    fn network(kind: Kind, connectivity: Connectivity, signal: Option<u8>) -> Network {
        Network {
            kind,
            connectivity,
            signal,
        }
    }

    #[test]
    fn wifi_shows_its_signal() {
        let line = network_line(network(Kind::Wifi, Connectivity::Full, Some(60)));
        assert_eq!(
            line,
            NetworkLine {
                kind: Text::Wifi,
                bars: Some(3),
                no_internet: false
            }
        );
    }

    #[test]
    fn a_cable_has_no_signal_bars() {
        let line = network_line(network(Kind::Wired, Connectivity::Full, Some(60)));
        assert_eq!(line.kind, Text::WiredNetwork);
        assert_eq!(line.bars, None);
    }

    #[test]
    fn no_internet_is_said_only_when_connected_and_checked() {
        let warns =
            |kind, connectivity| network_line(network(kind, connectivity, None)).no_internet;
        assert!(warns(Kind::Wifi, Connectivity::Limited));
        assert!(warns(Kind::Wired, Connectivity::None));
        assert!(!warns(Kind::Wifi, Connectivity::Full));
        assert!(!warns(Kind::Wifi, Connectivity::Unknown));
        // "No network" already says it.
        assert!(!warns(Kind::None, Connectivity::None));
        assert_eq!(
            network_line(network(Kind::None, Connectivity::None, None)).kind,
            Text::NoNetwork
        );
    }
}
