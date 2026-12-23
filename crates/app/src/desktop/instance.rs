//! One Reliure per library. The first launch listens on a loopback port drawn from the
//! configuration folder (so a throwaway library, `RELIURE_CONFIG_DIR`, gets its own); taking
//! that port is what makes it the first. A later launch connects instead and hands over its
//! files to add, or asks it to come to the front, then quits. A secret written in the
//! configuration folder proves the request comes from this user.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::app_state::AppEvent;

/// First line of every request: the protocol, should it ever change.
const HELLO: &str = "reliure-instance 1";
/// How long a launch waits for the first one to answer (it may still be starting).
const PATIENCE: Duration = Duration::from_secs(4);
/// A request is a few paths: anything bigger is not one.
const MAX_REQUEST: u64 = 1 << 20;

pub struct Listener {
    socket: TcpListener,
    secret: String,
}

/// What became of this launch.
pub enum Claim {
    /// This is the first Reliure of its library.
    First(Listener),
    /// Another Reliure has the files (or came to the front): this launch ends.
    Handed,
    /// No answer from the port (another program uses it): run on, alone.
    Alone,
}

/// Becomes the Reliure of this library, or hands `import` to the one already running.
pub fn claim(import: &[PathBuf]) -> Claim {
    let Ok(config) = reliure_core::paths::config_dir() else {
        return Claim::Alone;
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port(&config)));
    if let Ok(socket) = TcpListener::bind(address) {
        let secret = new_secret();
        if let Err(error) = write_secret(&config, &secret) {
            log::warn!("cannot write the instance secret: {error:#}");
            return Claim::Alone;
        }
        return Claim::First(Listener { socket, secret });
    }
    let started = Instant::now();
    loop {
        match hand_over(&config, address, import) {
            Ok(()) => return Claim::Handed,
            Err(error) if started.elapsed() > PATIENCE => {
                log::warn!("another program holds port {}: {error:#}", address.port());
                return Claim::Alone;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(150)),
        }
    }
}

/// Answers the other launches, on a thread of its own.
pub fn serve(listener: Listener, events: async_channel::Sender<AppEvent>) {
    std::thread::spawn(move || {
        for stream in listener.socket.incoming().flatten() {
            match read_request(stream, &listener.secret) {
                Ok(event) => {
                    if events.send_blocking(event).is_err() {
                        return;
                    }
                }
                Err(error) => log::warn!("instance request refused: {error:#}"),
            }
        }
    });
}

fn read_request(stream: TcpStream, secret: &str) -> anyhow::Result<AppEvent> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut lines = BufReader::new((&stream).take(MAX_REQUEST)).lines();
    let mut next = || lines.next().transpose().map(Option::unwrap_or_default);
    anyhow::ensure!(next()? == HELLO, "not a Reliure request");
    anyhow::ensure!(next()? == secret, "wrong secret");
    let command = next()?;
    let mut files = Vec::new();
    loop {
        let line = next()?;
        if line.is_empty() {
            break;
        }
        files.push(PathBuf::from(line));
    }
    let event = match command.as_str() {
        "show" => AppEvent::Activate,
        "add" if !files.is_empty() => AppEvent::ImportFiles(files),
        _ => anyhow::bail!("unknown request {command:?}"),
    };
    (&stream).write_all(b"ok\n")?;
    Ok(event)
}

fn hand_over(config: &Path, address: SocketAddr, import: &[PathBuf]) -> anyhow::Result<()> {
    let secret = std::fs::read_to_string(config.join(SECRET_FILE))?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(500))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut request = format!("{HELLO}\n{}\n", secret.trim());
    request.push_str(if import.is_empty() { "show\n" } else { "add\n" });
    for file in import {
        request.push_str(&file.to_string_lossy());
        request.push('\n');
    }
    request.push('\n');
    stream.write_all(request.as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    anyhow::ensure!(answer.trim() == "ok", "no answer");
    Ok(())
}

const SECRET_FILE: &str = "instance-secret";

fn write_secret(config: &Path, secret: &str) -> std::io::Result<()> {
    let path = config.join(SECRET_FILE);
    std::fs::write(&path, secret)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// 128 random bits: the standard library seeds each `RandomState` from the system.
fn new_secret() -> String {
    let half = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", half(), half())
}

/// A port of the dynamic range, the same for the same configuration folder.
fn port(config: &Path) -> u16 {
    // FNV-1a: stable from one version of Rust to the next, unlike `DefaultHasher`.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in config.to_string_lossy().bytes() {
        hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    }
    49152 + (hash % 16000) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reaches_the_first_reliure_with_its_secret_only() {
        let config = tempfile::tempdir().unwrap();
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = socket.local_addr().unwrap();
        write_secret(config.path(), "s3cret").unwrap();
        let (events, received) = async_channel::unbounded();
        serve(
            Listener {
                socket,
                secret: "s3cret".into(),
            },
            events,
        );

        let files = vec![
            PathBuf::from("/livres/a.epub"),
            PathBuf::from("/livres/b.pdf"),
        ];
        hand_over(config.path(), address, &files).unwrap();
        match received.recv_blocking().unwrap() {
            AppEvent::ImportFiles(got) => assert_eq!(got, files),
            other => panic!("{other:?}"),
        }
        hand_over(config.path(), address, &[]).unwrap();
        assert!(matches!(
            received.recv_blocking().unwrap(),
            AppEvent::Activate
        ));

        write_secret(config.path(), "faux").unwrap();
        assert!(hand_over(config.path(), address, &files).is_err());
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn each_library_has_its_port() {
        let (a, b) = (port(Path::new("/a/Reliure")), port(Path::new("/b/Reliure")));
        assert_ne!(a, b);
        assert_eq!(a, port(Path::new("/a/Reliure")));
        assert!(a >= 49152);
        assert_ne!(new_secret(), new_secret());
    }
}
