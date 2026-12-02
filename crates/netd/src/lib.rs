//! The network service: tells the network's state over D-Bus.
//!
//! It reads the state from NetworkManager, the base system's own network
//! daemon, and serves the little the status bar needs under our own name
//! (`services::network`). It never passes on a network's name. Managing
//! connections is not here yet, and the strength of a mobile signal comes
//! with the telephony service.

pub mod nm;

use branding::Component;
use services::{
    bus_name,
    network::{Kind, Network, NetworkStatus},
    object_path, string, unsigned,
    watch::{Changes, Target, get, get_all},
    zbus::{self, Connection, OwnedObjectPath, Variant},
};

/// The strength of the access point a Wi-Fi connection uses, 0 to 100.
///
/// NetworkManager keeps it three objects away: the connection's device,
/// that device's access point, and the access point's strength.
async fn wifi_strength(source: &Connection, connection: &str) -> Option<u8> {
    let devices = get(source, nm::SERVICE, connection, nm::ACTIVE, "Devices").await?;
    let devices: Vec<OwnedObjectPath> = devices.try_into().ok()?;
    let device = devices.first()?;
    let point = get(
        source,
        nm::SERVICE,
        device.as_str(),
        nm::WIRELESS,
        "ActiveAccessPoint",
    )
    .await?;
    let Variant::ObjectPath(point) = &*point else {
        return None;
    };
    let strength = get(
        source,
        nm::SERVICE,
        point.as_str(),
        nm::ACCESS_POINT,
        "Strength",
    )
    .await?;
    services::percent(&strength)
}

/// What NetworkManager says now.
async fn read(source: &Connection) -> Network {
    let Some(manager) = get_all(source, nm::SERVICE, nm::PATH, nm::MANAGER).await else {
        return Network::UNKNOWN;
    };
    let kind = nm::kind(string(&manager, "PrimaryConnectionType").unwrap_or_default());
    let signal = match (kind, manager.get("PrimaryConnection").map(|value| &**value)) {
        (Kind::Wifi, Some(Variant::ObjectPath(connection))) => {
            wifi_strength(source, connection.as_str()).await
        }
        _ => None,
    };
    Network {
        kind,
        connectivity: nm::connectivity(
            unsigned(&manager, "Connectivity").unwrap_or(0),
            unsigned(&manager, "State").unwrap_or(0),
        ),
        signal,
    }
}

/// Serves the network object on `export` and keeps it equal to what
/// NetworkManager says on `source`, until either connection closes.
///
/// While NetworkManager is not running the service says there is no
/// connection, and picks NetworkManager up when it starts.
pub async fn run(source: &Connection, export: &Connection) -> zbus::Result<()> {
    let path = object_path(Component::Network);
    export
        .object_server()
        .at(path.as_str(), NetworkStatus::default())
        .await?;
    let status = export
        .object_server()
        .interface::<_, NetworkStatus>(path.as_str())
        .await?;

    // Every object of NetworkManager: the signal strength changes on an
    // access point, and which one is in use changes on others.
    let mut changes = Changes::new(
        source,
        &[Target {
            service: nm::SERVICE,
            path: None,
        }],
    )
    .await?;
    let mut named = false;
    loop {
        NetworkStatus::publish(&status, read(source).await).await?;
        // The name is taken after the first reading, so a caller that
        // finds the service never sees an empty answer first.
        if !named {
            export.request_name(bus_name(Component::Network)).await?;
            named = true;
        }
        if !changes.next().await {
            return Ok(());
        }
    }
}
