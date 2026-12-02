//! Following the power and network services from a program that draws.

use branding::Component;
use zbus::Connection;

use crate::{
    Bus, bus_name, interface_name,
    network::{self, Network},
    object_path,
    power::{self, Battery},
    watch::{Changes, Target, get_all},
};

/// What the services say, for a status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    /// The battery. `None` if there is none, or the power service is not
    /// running.
    pub battery: Option<Battery>,
    /// The network. `None` if the network service is not running.
    pub network: Option<Network>,
}

/// Reads what both services say now.
pub async fn read(connection: &Connection) -> Status {
    let properties = async |component: Component| {
        get_all(
            connection,
            &bus_name(component),
            &object_path(component),
            &interface_name(component),
        )
        .await
    };
    Status {
        battery: properties(Component::Power)
            .await
            .as_ref()
            .and_then(power::battery),
        network: properties(Component::Network)
            .await
            .as_ref()
            .and_then(network::network),
    }
}

/// Follows both services on `connection` until it closes, calling
/// `changed` with the first reading and with every later one that
/// differs. A service that is not running, or stops, reads as `None`, and
/// is picked up when it starts.
pub async fn follow(connection: &Connection, mut changed: impl FnMut(Status)) -> zbus::Result<()> {
    let power = bus_name(Component::Power);
    let power_path = object_path(Component::Power);
    let network = bus_name(Component::Network);
    let network_path = object_path(Component::Network);
    let mut changes = Changes::new(
        connection,
        &[
            Target {
                service: &power,
                path: Some(&power_path),
            },
            Target {
                service: &network,
                path: Some(&network_path),
            },
        ],
    )
    .await?;
    let mut last = None;
    loop {
        let status = read(connection).await;
        if last != Some(status) {
            last = Some(status);
            changed(status);
        }
        if !changes.next().await {
            return Ok(());
        }
    }
}

/// Follows both services from a thread of its own, for a program that has
/// no async runtime. `changed` is called on that thread. Without a bus
/// there is nothing to follow, and `changed` is never called.
pub fn spawn(bus: Bus, changed: impl FnMut(Status) + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("services".to_owned())
        .spawn(move || {
            let result = zbus::block_on(async {
                let connection = bus.connect().await?;
                follow(&connection, changed).await
            });
            if let Err(error) = result {
                eprintln!("cannot follow the system services: {error}");
            }
        })
        .map(drop)
}
