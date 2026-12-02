//! The power service's contract: the battery.

use zbus::{interface, object_server::InterfaceRef};

use crate::{Properties, boolean, percent, string};

/// What the battery is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryState {
    /// Taking charge.
    Charging,
    /// Running the phone.
    Discharging,
    /// Full, and plugged in.
    Full,
    /// Not known.
    Unknown,
}

impl BatteryState {
    /// The word for this state on the bus.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Charging => "charging",
            Self::Discharging => "discharging",
            Self::Full => "full",
            Self::Unknown => "unknown",
        }
    }

    /// The state for a word from the bus. A word this version does not
    /// know, from a newer service, is [`BatteryState::Unknown`].
    #[must_use]
    pub fn from_word(word: &str) -> Self {
        match word {
            "charging" => Self::Charging,
            "discharging" => Self::Discharging,
            "full" => Self::Full,
            _ => Self::Unknown,
        }
    }
}

/// A battery's level and state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// How full it is, 0 to 100.
    pub percent: u8,
    /// What it is doing.
    pub state: BatteryState,
}

/// Reads the battery from the power service's properties. `None` if there
/// is no battery, or the properties are not the power service's.
#[must_use]
pub fn battery(properties: &Properties) -> Option<Battery> {
    if !boolean(properties, "BatteryPresent")? {
        return None;
    }
    Some(Battery {
        percent: percent(properties.get("BatteryPercent")?)?,
        state: string(properties, "BatteryState")
            .map_or(BatteryState::Unknown, BatteryState::from_word),
    })
}

/// The object the power service serves.
#[derive(Debug, Default)]
pub struct Power {
    battery: Option<Battery>,
}

// The interface name must be written out for the macro. A test below keeps
// it equal to the name built from the `branding` crate.
#[interface(name = "dev.sagron.bazeletos.Power1")]
impl Power {
    /// Whether the device has a battery. The other two properties mean
    /// nothing while this is false.
    #[zbus(property)]
    fn battery_present(&self) -> bool {
        self.battery.is_some()
    }

    /// How full the battery is, 0 to 100.
    #[zbus(property)]
    fn battery_percent(&self) -> u8 {
        self.battery.map_or(0, |battery| battery.percent)
    }

    /// `charging`, `discharging`, `full` or `unknown`.
    #[zbus(property)]
    fn battery_state(&self) -> &str {
        self.battery
            .map_or(BatteryState::Unknown, |battery| battery.state)
            .as_str()
    }
}

impl Power {
    /// Sets the battery and tells everyone listening what changed.
    pub async fn publish(this: &InterfaceRef<Self>, battery: Option<Battery>) -> zbus::Result<()> {
        let mut power = this.get_mut().await;
        let old = std::mem::replace(&mut power.battery, battery);
        let emitter = this.signal_emitter();
        if old.is_some() != battery.is_some() {
            power.battery_present_changed(emitter).await?;
        }
        if old.map(|battery| battery.percent) != battery.map(|battery| battery.percent) {
            power.battery_percent_changed(emitter).await?;
        }
        if old.map(|battery| battery.state) != battery.map(|battery| battery.state) {
            power.battery_state_changed(emitter).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use branding::Component;
    use zbus::{OwnedVariant, Variant, object_server::Interface};

    use super::*;

    fn properties(entries: Vec<(&str, Variant<'static>)>) -> Properties {
        entries
            .into_iter()
            .map(|(name, value)| {
                (
                    name.to_owned(),
                    OwnedVariant::try_from(value).expect("a plain value"),
                )
            })
            .collect()
    }

    #[test]
    fn the_interface_name_matches_branding() {
        assert_eq!(
            Power::name().as_str(),
            crate::interface_name(Component::Power)
        );
    }

    #[test]
    fn a_battery_is_read_from_the_properties() {
        let read = battery(&properties(vec![
            ("BatteryPresent", Variant::Bool(true)),
            ("BatteryPercent", Variant::U8(62)),
            ("BatteryState", Variant::from("charging")),
        ]));
        assert_eq!(
            read,
            Some(Battery {
                percent: 62,
                state: BatteryState::Charging
            })
        );
    }

    #[test]
    fn no_battery_when_absent_or_not_readable() {
        assert_eq!(
            battery(&properties(vec![
                ("BatteryPresent", Variant::Bool(false)),
                ("BatteryPercent", Variant::U8(0)),
            ])),
            None
        );
        assert_eq!(battery(&properties(vec![])), None);
        assert_eq!(
            battery(&properties(vec![
                ("BatteryPresent", Variant::Bool(true)),
                ("BatteryPercent", Variant::from("lots")),
            ])),
            None
        );
    }

    #[test]
    fn an_unknown_state_word_is_unknown() {
        let read = battery(&properties(vec![
            ("BatteryPresent", Variant::Bool(true)),
            ("BatteryPercent", Variant::U8(200)),
            ("BatteryState", Variant::from("levitating")),
        ]));
        assert_eq!(
            read,
            Some(Battery {
                percent: 100,
                state: BatteryState::Unknown
            })
        );
    }

    #[test]
    fn state_words_round_trip() {
        for state in [
            BatteryState::Charging,
            BatteryState::Discharging,
            BatteryState::Full,
            BatteryState::Unknown,
        ] {
            assert_eq!(BatteryState::from_word(state.as_str()), state);
        }
    }
}
