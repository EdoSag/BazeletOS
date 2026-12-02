//! The network service against a stand-in for NetworkManager, on a private
//! bus.

use std::time::Duration;

use branding::Component;
use services::{
    bus_name, client,
    network::{Connectivity, Kind, Network},
    object_path,
    testing::{self, TestBus, Watchdog},
    watch::{Changes, Target},
};
use zbus::{Connection, OwnedObjectPath, interface};

const CONNECTION: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";
const DEVICE: &str = "/org/freedesktop/NetworkManager/Devices/2";
const POINT: &str = "/org/freedesktop/NetworkManager/AccessPoint/3";

fn path(path: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).expect("a valid path")
}

struct Manager {
    connectivity: u32,
    state: u32,
    primary_type: String,
    primary: OwnedObjectPath,
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        self.connectivity
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state
    }

    #[zbus(property)]
    fn primary_connection_type(&self) -> &str {
        &self.primary_type
    }

    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        self.primary.clone()
    }
}

struct Active;

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(DEVICE)]
    }
}

struct Wireless;

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        path(POINT)
    }
}

struct AccessPoint {
    strength: u8,
    /// The network's name. The service must never pass it on.
    ssid: Vec<u8>,
}

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl AccessPoint {
    #[zbus(property)]
    fn strength(&self) -> u8 {
        self.strength
    }

    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        self.ssid.clone()
    }
}

/// Starts a stand-in NetworkManager on Wi-Fi, on its own connection.
async fn network_manager(bus: &TestBus) -> Connection {
    let connection = bus.connect().await;
    let server = connection.object_server();
    let manager = Manager {
        connectivity: 4,
        state: 70,
        primary_type: "802-11-wireless".to_owned(),
        primary: path(CONNECTION),
    };
    server
        .at(netd::nm::PATH, manager)
        .await
        .expect("the manager is served");
    server
        .at(CONNECTION, Active)
        .await
        .expect("the connection is served");
    server
        .at(DEVICE, Wireless)
        .await
        .expect("the device is served");
    let point = AccessPoint {
        strength: 64,
        ssid: b"HomeNetwork".to_vec(),
    };
    server
        .at(POINT, point)
        .await
        .expect("the access point is served");
    connection
        .request_name(netd::nm::SERVICE)
        .await
        .expect("the name is free");
    connection
}

/// Runs the service on a thread of its own, as its program does.
fn start_service(bus: &TestBus) {
    let address = bus.address();
    std::thread::spawn(move || {
        let _ = zbus::block_on(async {
            let source = testing::connect(&address).await;
            let export = testing::connect(&address).await;
            netd::run(&source, &export).await
        });
    });
}

/// Waits until a caller reads `wanted` from the service.
async fn expect(connection: &Connection, wanted: Network) {
    let service = bus_name(Component::Network);
    let path = object_path(Component::Network);
    let mut changes = Changes::new(
        connection,
        &[Target {
            service: &service,
            path: Some(&path),
        }],
    )
    .await
    .expect("the bus takes match rules");
    while client::read(connection).await.network != Some(wanted) {
        assert!(changes.next().await, "the bus went away");
    }
}

#[test]
fn the_network_follows_network_manager() {
    let _watchdog = Watchdog::start(Duration::from_secs(30));
    let bus = TestBus::start();
    zbus::block_on(async {
        let nm = network_manager(&bus).await;
        start_service(&bus);
        let caller = bus.connect().await;
        expect(
            &caller,
            Network {
                kind: Kind::Wifi,
                connectivity: Connectivity::Full,
                signal: Some(64),
            },
        )
        .await;

        // The signal weakens: only the access point says so.
        let point = nm
            .object_server()
            .interface::<_, AccessPoint>(POINT)
            .await
            .expect("the access point is served");
        {
            let mut point_now = point.get_mut().await;
            point_now.strength = 30;
            point_now
                .strength_changed(point.signal_emitter())
                .await
                .expect("the signal is sent");
        }
        expect(
            &caller,
            Network {
                kind: Kind::Wifi,
                connectivity: Connectivity::Full,
                signal: Some(30),
            },
        )
        .await;

        // A cable takes over, behind a sign-in page.
        let manager = nm
            .object_server()
            .interface::<_, Manager>(netd::nm::PATH)
            .await
            .expect("the manager is served");
        {
            let mut manager_now = manager.get_mut().await;
            manager_now.primary_type = "802-3-ethernet".to_owned();
            manager_now.connectivity = 2;
            manager_now
                .primary_connection_type_changed(manager.signal_emitter())
                .await
                .expect("the signal is sent");
            manager_now
                .connectivity_changed(manager.signal_emitter())
                .await
                .expect("the signal is sent");
        }
        expect(
            &caller,
            Network {
                kind: Kind::Wired,
                connectivity: Connectivity::Limited,
                signal: None,
            },
        )
        .await;

        // NetworkManager stops: nothing is known.
        drop((point, manager));
        nm.close().await.expect("the connection closes");
        expect(&caller, Network::UNKNOWN).await;
    });
}

#[test]
fn the_network_name_is_never_passed_on() {
    let _watchdog = Watchdog::start(Duration::from_secs(30));
    let bus = TestBus::start();
    zbus::block_on(async {
        let _nm = network_manager(&bus).await;
        start_service(&bus);
        let caller = bus.connect().await;
        expect(
            &caller,
            Network {
                kind: Kind::Wifi,
                connectivity: Connectivity::Full,
                signal: Some(64),
            },
        )
        .await;
        let properties = services::watch::get_all(
            &caller,
            &bus_name(Component::Network),
            &object_path(Component::Network),
            &services::interface_name(Component::Network),
        )
        .await
        .expect("the service answers");
        let mut names: Vec<&str> = properties.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["Connectivity", "Kind", "SignalKnown", "SignalPercent"]
        );
        assert!(!format!("{properties:?}").contains("HomeNetwork"));
    });
}

#[test]
fn nothing_is_known_without_network_manager() {
    let _watchdog = Watchdog::start(Duration::from_secs(30));
    let bus = TestBus::start();
    zbus::block_on(async {
        start_service(&bus);
        let caller = bus.connect().await;
        expect(&caller, Network::UNKNOWN).await;
    });
}
