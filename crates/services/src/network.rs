//! The network service's contract: whether there is a network, of what
//! kind, and how strong.
//!
//! It names no network. A Wi-Fi network's name tells where the phone is,
//! and the status bar does not need it.

use zbus::{interface, object_server::InterfaceRef};

use crate::{Properties, boolean, percent, string};

/// The kind of connection that carries traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// No connection.
    None,
    /// Wi-Fi.
    Wifi,
    /// The mobile network.
    Mobile,
    /// A cable.
    Wired,
    /// Something else, such as a USB or Bluetooth link.
    Other,
}

impl Kind {
    /// The word for this kind on the bus.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Wifi => "wifi",
            Self::Mobile => "mobile",
            Self::Wired => "wired",
            Self::Other => "other",
        }
    }

    /// The kind for a word from the bus. A word this version does not know
    /// is [`Kind::Other`]: there is a connection, of a kind we cannot name.
    #[must_use]
    pub fn from_word(word: &str) -> Self {
        match word {
            "none" => Self::None,
            "wifi" => Self::Wifi,
            "mobile" => Self::Mobile,
            "wired" => Self::Wired,
            _ => Self::Other,
        }
    }
}

/// How far the connection reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connectivity {
    /// Not known, for example because nothing checks.
    Unknown,
    /// Nothing can be reached.
    None,
    /// The local network, but not the internet: a sign-in page, or a
    /// router with no way out.
    Limited,
    /// The internet.
    Full,
}

impl Connectivity {
    /// The word for this on the bus.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::None => "none",
            Self::Limited => "limited",
            Self::Full => "full",
        }
    }

    /// The connectivity for a word from the bus. A word this version does
    /// not know is [`Connectivity::Unknown`].
    #[must_use]
    pub fn from_word(word: &str) -> Self {
        match word {
            "none" => Self::None,
            "limited" => Self::Limited,
            "full" => Self::Full,
            _ => Self::Unknown,
        }
    }
}

/// The state of the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Network {
    /// The kind of connection that carries traffic.
    pub kind: Kind,
    /// How far it reaches.
    pub connectivity: Connectivity,
    /// Signal strength, 0 to 100, for a radio connection whose strength is
    /// known.
    pub signal: Option<u8>,
}

impl Network {
    /// No connection, and nothing known beyond that.
    pub const UNKNOWN: Self = Self {
        kind: Kind::None,
        connectivity: Connectivity::Unknown,
        signal: None,
    };
}

/// Reads the network from the network service's properties. `None` if the
/// properties are not the network service's.
#[must_use]
pub fn network(properties: &Properties) -> Option<Network> {
    let signal = if boolean(properties, "SignalKnown").unwrap_or(false) {
        properties.get("SignalPercent").and_then(percent)
    } else {
        None
    };
    Some(Network {
        kind: Kind::from_word(string(properties, "Kind")?),
        connectivity: string(properties, "Connectivity")
            .map_or(Connectivity::Unknown, Connectivity::from_word),
        signal,
    })
}

/// The object the network service serves.
#[derive(Debug)]
pub struct NetworkStatus {
    network: Network,
}

impl Default for NetworkStatus {
    fn default() -> Self {
        Self {
            network: Network::UNKNOWN,
        }
    }
}

// The interface name must be written out for the macro. A test below keeps
// it equal to the name built from the `branding` crate.
#[interface(name = "dev.sagron.bazeletos.Network1")]
impl NetworkStatus {
    /// The kind of connection that carries traffic: `none`, `wifi`,
    /// `mobile`, `wired` or `other`.
    #[zbus(property)]
    fn kind(&self) -> &str {
        self.network.kind.as_str()
    }

    /// How far the connection reaches: `unknown`, `none`, `limited` or
    /// `full`.
    #[zbus(property)]
    fn connectivity(&self) -> &str {
        self.network.connectivity.as_str()
    }

    /// Whether the signal strength is known. `SignalPercent` means nothing
    /// while this is false.
    #[zbus(property)]
    fn signal_known(&self) -> bool {
        self.network.signal.is_some()
    }

    /// Signal strength, 0 to 100.
    #[zbus(property)]
    fn signal_percent(&self) -> u8 {
        self.network.signal.unwrap_or(0)
    }
}

impl NetworkStatus {
    /// Sets the state and tells everyone listening what changed.
    pub async fn publish(this: &InterfaceRef<Self>, network: Network) -> zbus::Result<()> {
        let mut status = this.get_mut().await;
        let old = std::mem::replace(&mut status.network, network);
        let emitter = this.signal_emitter();
        if old.kind != network.kind {
            status.kind_changed(emitter).await?;
        }
        if old.connectivity != network.connectivity {
            status.connectivity_changed(emitter).await?;
        }
        if old.signal.is_some() != network.signal.is_some() {
            status.signal_known_changed(emitter).await?;
        }
        if old.signal != network.signal {
            status.signal_percent_changed(emitter).await?;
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
            NetworkStatus::name().as_str(),
            crate::interface_name(Component::Network)
        );
    }

    #[test]
    fn a_network_is_read_from_the_properties() {
        let read = network(&properties(vec![
            ("Kind", Variant::from("wifi")),
            ("Connectivity", Variant::from("full")),
            ("SignalKnown", Variant::Bool(true)),
            ("SignalPercent", Variant::U8(71)),
        ]));
        assert_eq!(
            read,
            Some(Network {
                kind: Kind::Wifi,
                connectivity: Connectivity::Full,
                signal: Some(71)
            })
        );
    }

    #[test]
    fn the_signal_counts_only_when_known() {
        let read = network(&properties(vec![
            ("Kind", Variant::from("wired")),
            ("Connectivity", Variant::from("limited")),
            ("SignalKnown", Variant::Bool(false)),
            ("SignalPercent", Variant::U8(71)),
        ]));
        assert_eq!(read.and_then(|network| network.signal), None);
    }

    #[test]
    fn words_from_a_newer_service_do_not_break_the_reading() {
        let read = network(&properties(vec![
            ("Kind", Variant::from("satellite")),
            ("Connectivity", Variant::from("interplanetary")),
        ]));
        assert_eq!(
            read,
            Some(Network {
                kind: Kind::Other,
                connectivity: Connectivity::Unknown,
                signal: None
            })
        );
        assert_eq!(network(&properties(vec![])), None);
    }

    #[test]
    fn words_round_trip() {
        for kind in [
            Kind::None,
            Kind::Wifi,
            Kind::Mobile,
            Kind::Wired,
            Kind::Other,
        ] {
            assert_eq!(Kind::from_word(kind.as_str()), kind);
        }
        for connectivity in [
            Connectivity::Unknown,
            Connectivity::None,
            Connectivity::Limited,
            Connectivity::Full,
        ] {
            assert_eq!(Connectivity::from_word(connectivity.as_str()), connectivity);
        }
    }
}
