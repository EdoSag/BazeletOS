//! Reading UPower's answers.
//!
//! UPower's "display device" is the one battery a status bar should show:
//! UPower combines all batteries of the device into it.

use services::{
    Properties, boolean, percent,
    power::{Battery, BatteryState},
    unsigned,
};

/// UPower's bus name.
pub const SERVICE: &str = "org.freedesktop.UPower";
/// The path of the display device.
pub const DISPLAY_DEVICE: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
/// The interface of a UPower device.
pub const DEVICE: &str = "org.freedesktop.UPower.Device";

/// The battery state for UPower's `State` number.
#[must_use]
pub const fn state(upower: u32) -> BatteryState {
    match upower {
        1 => BatteryState::Charging,
        // Discharging, empty, and about to discharge.
        2 | 3 | 6 => BatteryState::Discharging,
        4 => BatteryState::Full,
        // 0 is unknown. 5 is "pending charge": plugged in but not taking
        // charge, which is neither charging nor full.
        _ => BatteryState::Unknown,
    }
}

/// The battery from the display device's properties, or `None` if the
/// device has no battery.
#[must_use]
pub fn battery(device: &Properties) -> Option<Battery> {
    if !boolean(device, "IsPresent")? {
        return None;
    }
    Some(Battery {
        percent: percent(device.get("Percentage")?)?,
        state: unsigned(device, "State").map_or(BatteryState::Unknown, state),
    })
}

#[cfg(test)]
mod tests {
    use services::zbus::{OwnedVariant, Variant};

    use super::*;

    fn device(present: bool, percentage: f64, state: u32) -> Properties {
        [
            ("IsPresent", Variant::Bool(present)),
            ("Percentage", Variant::F64(percentage)),
            ("State", Variant::U32(state)),
        ]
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
    fn a_charging_battery() {
        assert_eq!(
            battery(&device(true, 41.7, 1)),
            Some(Battery {
                percent: 42,
                state: BatteryState::Charging
            })
        );
    }

    #[test]
    fn a_desktop_has_no_battery() {
        assert_eq!(battery(&device(false, 0.0, 0)), None);
        assert_eq!(battery(&Properties::new()), None);
    }

    #[test]
    fn a_wild_percentage_is_cut_to_range() {
        assert_eq!(
            battery(&device(true, 1e9, 2)).map(|battery| battery.percent),
            Some(100)
        );
        assert_eq!(
            battery(&device(true, -5.0, 2)).map(|battery| battery.percent),
            Some(0)
        );
        assert_eq!(battery(&device(true, f64::NAN, 2)), None);
    }

    #[test]
    fn every_upower_state_has_a_meaning() {
        assert_eq!(state(0), BatteryState::Unknown);
        assert_eq!(state(1), BatteryState::Charging);
        assert_eq!(state(2), BatteryState::Discharging);
        assert_eq!(state(3), BatteryState::Discharging);
        assert_eq!(state(4), BatteryState::Full);
        assert_eq!(state(5), BatteryState::Unknown);
        assert_eq!(state(6), BatteryState::Discharging);
        assert_eq!(state(77), BatteryState::Unknown);
    }
}
