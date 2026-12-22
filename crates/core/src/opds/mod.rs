//! OPDS 1.1 catalog and HTTP server for local readers.

mod catalog;
mod feed;
mod files;
mod server;

use std::net::{Ipv4Addr, SocketAddrV4};

pub use server::OpdsServer;

fn valid_cover_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && !name.contains("..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

/// Address displayed to the reader. The listener itself binds to all IPv4 interfaces.
pub fn public_url(port: u16) -> String {
    format!("http://{}/", public_address(port))
}

pub fn public_address(port: u16) -> SocketAddrV4 {
    let address = if_addrs::get_if_addrs()
        .ok()
        .and_then(|interfaces| {
            interfaces
                .into_iter()
                .find_map(|interface| match interface.ip() {
                    std::net::IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
                    _ => None,
                })
        })
        .unwrap_or(Ipv4Addr::LOCALHOST);
    SocketAddrV4::new(address, port)
}
