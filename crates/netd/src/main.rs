//! The network service's program. See the library for what it does.

use std::process::ExitCode;

use branding::Component;
use services::{
    Bus,
    zbus::{self, Connection},
};

fn main() -> ExitCode {
    let bus = Bus::from_env(|name| std::env::var(name).ok());
    let result = zbus::block_on(async {
        // NetworkManager is always on the system bus.
        let source = Connection::system().await?;
        let export = match bus {
            Bus::System => source.clone(),
            Bus::Session => Connection::session().await?,
        };
        netd::run(&source, &export).await
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}: {error}", Component::Network.app_id());
            ExitCode::FAILURE
        }
    }
}
