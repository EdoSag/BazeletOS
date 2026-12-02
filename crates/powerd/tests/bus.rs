//! The power service against a stand-in for UPower, on a private bus.

use std::time::Duration;

use branding::Component;
use services::{
    bus_name, client, object_path,
    power::{Battery, BatteryState},
    testing::{self, TestBus, Watchdog},
    watch::{Changes, Target},
};
use zbus::{Connection, interface};

/// What UPower's display device says, as far as the service reads it.
struct Device {
    present: bool,
    percentage: f64,
    state: u32,
}

#[interface(name = "org.freedesktop.UPower.Device")]
impl Device {
    #[zbus(property)]
    fn is_present(&self) -> bool {
        self.present
    }

    #[zbus(property)]
    fn percentage(&self) -> f64 {
        self.percentage
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state
    }
}

/// Starts a stand-in UPower on its own connection.
async fn upower(bus: &TestBus, device: Device) -> Connection {
    let connection = bus.connect().await;
    connection
        .object_server()
        .at(powerd::upower::DISPLAY_DEVICE, device)
        .await
        .expect("the device is served");
    connection
        .request_name(powerd::upower::SERVICE)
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
            powerd::run(&source, &export).await
        });
    });
}

/// Waits until a caller reads `wanted` from the service.
async fn expect(connection: &Connection, wanted: Option<Battery>) {
    let service = bus_name(Component::Power);
    let path = object_path(Component::Power);
    let mut changes = Changes::new(
        connection,
        &[Target {
            service: &service,
            path: Some(&path),
        }],
    )
    .await
    .expect("the bus takes match rules");
    while client::read(connection).await.battery != wanted {
        assert!(changes.next().await, "the bus went away");
    }
}

#[test]
fn the_battery_follows_upower() {
    let _watchdog = Watchdog::start(Duration::from_secs(30));
    let bus = TestBus::start();
    zbus::block_on(async {
        let upower = upower(
            &bus,
            Device {
                present: true,
                percentage: 80.4,
                state: 2,
            },
        )
        .await;
        start_service(&bus);
        let caller = bus.connect().await;
        expect(
            &caller,
            Some(Battery {
                percent: 80,
                state: BatteryState::Discharging,
            }),
        )
        .await;

        // Plugged in.
        let device = upower
            .object_server()
            .interface::<_, Device>(powerd::upower::DISPLAY_DEVICE)
            .await
            .expect("the device is served");
        {
            let mut device_now = device.get_mut().await;
            device_now.state = 1;
            device_now.percentage = 81.0;
            device_now
                .state_changed(device.signal_emitter())
                .await
                .expect("the signal is sent");
            device_now
                .percentage_changed(device.signal_emitter())
                .await
                .expect("the signal is sent");
        }
        expect(
            &caller,
            Some(Battery {
                percent: 81,
                state: BatteryState::Charging,
            }),
        )
        .await;

        // UPower stops: no battery to tell of.
        drop(device);
        upower.close().await.expect("the connection closes");
        expect(&caller, None).await;

        // And comes back.
        let _upower = self::upower(
            &bus,
            Device {
                present: true,
                percentage: 100.0,
                state: 4,
            },
        )
        .await;
        expect(
            &caller,
            Some(Battery {
                percent: 100,
                state: BatteryState::Full,
            }),
        )
        .await;
    });
}

#[test]
fn no_battery_without_upower() {
    let _watchdog = Watchdog::start(Duration::from_secs(30));
    let bus = TestBus::start();
    zbus::block_on(async {
        start_service(&bus);
        let caller = bus.connect().await;
        // The service must be there, saying there is no battery.
        let service = bus_name(Component::Power);
        let path = object_path(Component::Power);
        let mut changes = Changes::new(
            &caller,
            &[Target {
                service: &service,
                path: Some(&path),
            }],
        )
        .await
        .expect("the bus takes match rules");
        loop {
            let properties = services::watch::get_all(
                &caller,
                &service,
                &path,
                &services::interface_name(Component::Power),
            )
            .await;
            if let Some(properties) = properties {
                assert_eq!(
                    services::boolean(&properties, "BatteryPresent"),
                    Some(false)
                );
                break;
            }
            assert!(changes.next().await, "the bus went away");
        }
    });
}
