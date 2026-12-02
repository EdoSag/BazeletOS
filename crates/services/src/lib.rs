//! The D-Bus contract between the system services and the programs that ask
//! them.
//!
//! Each service owns one well-known name and serves one object with one
//! interface. A service only tells what its callers need: the status bar
//! needs a battery level and whether there is a network, so that is all the
//! power and network services say. See
//! `docs/adr/0011-status-services-on-d-bus.md`.
//!
//! [`power`] and [`network`] hold both sides of each contract, the object a
//! service serves and the reading of it by a caller, so the two cannot
//! drift apart. [`watch`] follows another program's properties, and
//! [`client`] is what the shell uses to follow both services.

pub mod client;
pub mod network;
pub mod power;
#[cfg(feature = "testing")]
pub mod testing;
pub mod watch;

use std::collections::HashMap;

use branding::Component;
pub use zbus;
use zbus::{Connection, OwnedVariant};

/// The properties of one D-Bus interface, as `GetAll` returns them.
pub type Properties = HashMap<String, OwnedVariant>;

/// Which message bus a program talks to our services on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// The system bus, where the services live on a phone. Its policy says
    /// who may own each name and who may call it.
    System,
    /// The user's session bus, for running in a window on a desktop, where
    /// nothing may be installed into the system bus's policy.
    Session,
}

impl Bus {
    /// The bus the environment asks for: the session bus if the variable
    /// named by [`branding::service_bus_variable`] is `session`, the system
    /// bus otherwise.
    #[must_use]
    pub fn from_env(lookup: impl Fn(&str) -> Option<String>) -> Self {
        match lookup(&branding::service_bus_variable()).as_deref() {
            Some("session") => Self::Session,
            _ => Self::System,
        }
    }

    /// Connects to this bus.
    pub async fn connect(self) -> zbus::Result<Connection> {
        match self {
            Self::System => Connection::system().await,
            Self::Session => Connection::session().await,
        }
    }
}

/// The well-known bus name a service owns: its application ID.
#[must_use]
pub fn bus_name(component: Component) -> String {
    component.app_id()
}

/// The path of the one object a service serves: its bus name with slashes
/// for dots.
#[must_use]
pub fn object_path(component: Component) -> String {
    format!("/{}", component.app_id().replace('.', "/"))
}

/// The name of the interface on that object: the bus name and a version
/// number. A change that old callers cannot read gets a new number.
#[must_use]
pub fn interface_name(component: Component) -> String {
    format!("{}1", component.app_id())
}

/// A whole number of percent, from whatever number type a property has.
/// Anything out of range is cut to 0 or 100; a value that is not a number
/// is `None`.
#[must_use]
pub fn percent(value: &OwnedVariant) -> Option<u8> {
    use zbus::Variant;
    let number = match &**value {
        Variant::U8(n) => f64::from(*n),
        Variant::U32(n) => f64::from(*n),
        Variant::I32(n) => f64::from(*n),
        Variant::F64(n) => *n,
        _ => return None,
    };
    if number.is_nan() {
        return None;
    }
    // In range after the clamp, so the cast cannot lose anything.
    Some(number.round().clamp(0.0, 100.0) as u8)
}

/// The property `name` if it is a boolean.
#[must_use]
pub fn boolean(properties: &Properties, name: &str) -> Option<bool> {
    match &**properties.get(name)? {
        zbus::Variant::Bool(value) => Some(*value),
        _ => None,
    }
}

/// The property `name` if it is a string.
#[must_use]
pub fn string<'a>(properties: &'a Properties, name: &str) -> Option<&'a str> {
    match &**properties.get(name)? {
        zbus::Variant::Str(value) => Some(value.as_str()),
        _ => None,
    }
}

/// The property `name` if it is an unsigned 32-bit number.
#[must_use]
pub fn unsigned(properties: &Properties, name: &str) -> Option<u32> {
    match &**properties.get(name)? {
        zbus::Variant::U32(value) => Some(*value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_application_id() {
        assert_eq!(bus_name(Component::Power), "dev.sagron.bazeletos.Power");
        assert_eq!(object_path(Component::Power), "/dev/sagron/bazeletos/Power");
        assert_eq!(
            interface_name(Component::Network),
            "dev.sagron.bazeletos.Network1"
        );
    }

    #[test]
    fn the_system_bus_unless_the_session_bus_is_asked_for() {
        let with = |value: Option<&str>| {
            Bus::from_env(|name| {
                assert_eq!(name, "BAZELETOS_SERVICE_BUS");
                value.map(str::to_owned)
            })
        };
        assert_eq!(with(None), Bus::System);
        assert_eq!(with(Some("session")), Bus::Session);
        assert_eq!(with(Some("system")), Bus::System);
        assert_eq!(with(Some("anything")), Bus::System);
    }

    #[test]
    fn percent_is_cut_to_range() {
        let of = |variant: zbus::Variant<'static>| {
            percent(&OwnedVariant::try_from(variant).expect("a plain value"))
        };
        assert_eq!(of(zbus::Variant::F64(84.6)), Some(85));
        assert_eq!(of(zbus::Variant::F64(250.0)), Some(100));
        assert_eq!(of(zbus::Variant::F64(-3.0)), Some(0));
        assert_eq!(of(zbus::Variant::F64(f64::NAN)), None);
        assert_eq!(of(zbus::Variant::U8(200)), Some(100));
        assert_eq!(of(zbus::Variant::Bool(true)), None);
    }
}
