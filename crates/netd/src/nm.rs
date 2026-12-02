//! Reading NetworkManager's answers.

use services::network::{Connectivity, Kind};

/// NetworkManager's bus name.
pub const SERVICE: &str = "org.freedesktop.NetworkManager";
/// The path of its main object.
pub const PATH: &str = "/org/freedesktop/NetworkManager";
/// The interface of its main object.
pub const MANAGER: &str = "org.freedesktop.NetworkManager";
/// The interface of a connection that is up.
pub const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
/// The interface of a Wi-Fi device.
pub const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
/// The interface of a Wi-Fi access point.
pub const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";

/// The kind of connection for NetworkManager's `PrimaryConnectionType`,
/// which is empty when there is no connection.
#[must_use]
pub fn kind(connection_type: &str) -> Kind {
    match connection_type {
        "" => Kind::None,
        "802-11-wireless" => Kind::Wifi,
        "802-3-ethernet" => Kind::Wired,
        "gsm" | "cdma" => Kind::Mobile,
        _ => Kind::Other,
    }
}

/// How far the connection reaches, from NetworkManager's `Connectivity`
/// and `State` numbers.
///
/// `Connectivity` is the result of NetworkManager's own check against a
/// server. Where that check is switched off it stays unknown, and the
/// coarser `State` is the best there is.
#[must_use]
pub const fn connectivity(connectivity: u32, state: u32) -> Connectivity {
    match connectivity {
        1 => Connectivity::None,
        // A sign-in page in the way, or no way out to the internet.
        2 | 3 => Connectivity::Limited,
        4 => Connectivity::Full,
        _ => match state {
            // Asleep, disconnected, disconnecting or connecting.
            10..=40 => Connectivity::None,
            // Connected to the local network or the site only.
            50 | 60 => Connectivity::Limited,
            70 => Connectivity::Full,
            _ => Connectivity::Unknown,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_types() {
        assert_eq!(kind(""), Kind::None);
        assert_eq!(kind("802-11-wireless"), Kind::Wifi);
        assert_eq!(kind("802-3-ethernet"), Kind::Wired);
        assert_eq!(kind("gsm"), Kind::Mobile);
        assert_eq!(kind("cdma"), Kind::Mobile);
        assert_eq!(kind("bluetooth"), Kind::Other);
        assert_eq!(kind("wireguard"), Kind::Other);
    }

    #[test]
    fn the_connectivity_check_decides_when_it_ran() {
        assert_eq!(connectivity(1, 70), Connectivity::None);
        assert_eq!(connectivity(2, 70), Connectivity::Limited);
        assert_eq!(connectivity(3, 70), Connectivity::Limited);
        assert_eq!(connectivity(4, 20), Connectivity::Full);
    }

    #[test]
    fn the_state_decides_when_nothing_checked() {
        assert_eq!(connectivity(0, 70), Connectivity::Full);
        assert_eq!(connectivity(0, 60), Connectivity::Limited);
        assert_eq!(connectivity(0, 50), Connectivity::Limited);
        assert_eq!(connectivity(0, 40), Connectivity::None);
        assert_eq!(connectivity(0, 20), Connectivity::None);
        assert_eq!(connectivity(0, 10), Connectivity::None);
        assert_eq!(connectivity(0, 0), Connectivity::Unknown);
        assert_eq!(connectivity(99, 99), Connectivity::Unknown);
    }
}
