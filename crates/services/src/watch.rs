//! Following the properties of another program on the bus.
//!
//! The pattern is the same for a service following the base system and for
//! the shell following a service: subscribe to the signals that say
//! something changed, read everything, and read everything again after each
//! signal. Reading again instead of applying the signal's contents keeps
//! this small and cannot go out of step.

use std::{future::poll_fn, pin::Pin, task::Poll};

use zbus::{
    Connection, MatchRule, MessageStream, OwnedVariant, export::futures_core::Stream, message::Type,
};

use crate::Properties;

const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";

/// What to follow: a program by its well-known name, and either one of its
/// objects or all of them.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// The program's well-known bus name.
    pub service: &'a str,
    /// One object's path, or `None` for every object of the program.
    pub path: Option<&'a str>,
}

/// The signals that say a followed program's properties may have changed:
/// a property changed, or the program came or went.
pub struct Changes {
    streams: Vec<MessageStream>,
}

impl Changes {
    /// Starts listening. Do this before the first read, so no change
    /// between the read and the first [`Changes::next`] is missed.
    pub async fn new(connection: &Connection, targets: &[Target<'_>]) -> zbus::Result<Self> {
        let mut streams = Vec::new();
        for target in targets {
            let mut changed = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(target.service)
                .interface(PROPERTIES)
                .member("PropertiesChanged");
            if let Some(path) = target.path {
                changed = changed.path(path);
            }
            let owner = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(BUS)
                .interface(BUS)
                .member("NameOwnerChanged")
                .arg(0, target.service);
            for rule in [changed.build(), owner.build()] {
                streams.push(MessageStream::for_match_rule(rule?, connection, None).await?);
            }
        }
        Ok(Self { streams })
    }

    /// Waits until something changed. Changes that arrived together count
    /// as one, so a burst of signals costs one read. Returns `false` when
    /// the connection to the bus is gone.
    pub async fn next(&mut self) -> bool {
        poll_fn(|context| {
            let mut changed = false;
            for stream in &mut self.streams {
                loop {
                    match Pin::new(&mut *stream).poll_next(context) {
                        Poll::Ready(Some(_)) => changed = true,
                        Poll::Ready(None) => return Poll::Ready(false),
                        Poll::Pending => break,
                    }
                }
            }
            if changed {
                Poll::Ready(true)
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

/// All properties of one interface of an object, or `None` if the program
/// is not there or does not answer.
pub async fn get_all(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> Option<Properties> {
    let reply = connection
        .call_method(Some(service), path, Some(PROPERTIES), "GetAll", &interface)
        .await
        .ok()?;
    reply.body().deserialize().ok()
}

/// One property of an object, or `None` if it cannot be read.
pub async fn get(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
    property: &str,
) -> Option<OwnedVariant> {
    let reply = connection
        .call_method(
            Some(service),
            path,
            Some(PROPERTIES),
            "Get",
            &(interface, property),
        )
        .await
        .ok()?;
    reply.body().deserialize().ok()
}
