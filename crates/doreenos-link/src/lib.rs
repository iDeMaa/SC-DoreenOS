//! DoreenOS link: the LAN server the device connects to.
#![warn(missing_docs)]

/// The plain-HTTP helper port: the CA download, the install guide, and redirects to HTTPS.
pub mod helper;
/// Button presses from paired devices: the only input the action gate takes.
pub mod input;
/// Pairing codes, device tokens and the list of paired devices.
pub mod pairing;
/// HTTP routes and the server loop.
pub mod server;
/// `settings.toml`: the network address and ports.
pub mod settings;
/// Where secrets live: Windows Credential Manager, or memory in tests.
pub mod store;
/// The local certificate authority and the HTTPS server certificate.
pub mod tls;

mod lan_guard;
mod presence;
mod ws;
