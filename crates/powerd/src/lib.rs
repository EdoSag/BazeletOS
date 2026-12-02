//! The power service: tells the battery's state over D-Bus.
//!
//! It reads the battery from UPower, the base system's own power daemon,
//! and serves the little the status bar needs under our own name
//! (`services::power`). The shell then depends on our interface only, not
//! on which daemon the base system ships. Managing power, such as
//! suspending, is not here yet.

pub mod upower;

use branding::Component;
use services::{
    bus_name, object_path,
    power::Power,
    watch::{Changes, Target, get_all},
    zbus::{self, Connection},
};

/// Serves the power object on `export` and keeps it equal to what UPower
/// says on `source`, until either connection closes.
///
/// While UPower is not running the service says there is no battery, and
/// picks UPower up when it starts.
pub async fn run(source: &Connection, export: &Connection) -> zbus::Result<()> {
    let path = object_path(Component::Power);
    export
        .object_server()
        .at(path.as_str(), Power::default())
        .await?;
    let power = export
        .object_server()
        .interface::<_, Power>(path.as_str())
        .await?;

    let mut changes = Changes::new(
        source,
        &[Target {
            service: upower::SERVICE,
            path: Some(upower::DISPLAY_DEVICE),
        }],
    )
    .await?;
    let mut named = false;
    loop {
        let battery = get_all(
            source,
            upower::SERVICE,
            upower::DISPLAY_DEVICE,
            upower::DEVICE,
        )
        .await
        .as_ref()
        .and_then(upower::battery);
        Power::publish(&power, battery).await?;
        // The name is taken after the first reading, so a caller that
        // finds the service never sees an empty answer first.
        if !named {
            export.request_name(bus_name(Component::Power)).await?;
            named = true;
        }
        if !changes.next().await {
            return Ok(());
        }
    }
}
