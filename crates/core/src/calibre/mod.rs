//! Calibre wireless interoperability. Reliure accepts the connection and drives the session.

mod metadata;
pub mod protocol;
mod server;
mod session;

pub use server::{BROADCAST_PORTS, DeviceEvent, Server, ServerConfig};
pub use session::{DeviceInfo, Session};
