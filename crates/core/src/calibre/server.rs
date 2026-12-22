use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

use super::Session;

pub const BROADCAST_PORTS: [u16; 5] = [54982, 48123, 39001, 44044, 59678];
const CLIENT: &str = "calibre wireless device client";
const POLL: Duration = Duration::from_millis(25);
const SESSION_POLL: Duration = Duration::from_millis(100);
const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    Connected(String),
    Disconnected,
}

#[derive(Clone)]
pub struct ServerConfig {
    pub library_name: String,
    pub library_uuid: String,
    pub bind_ip: Ipv4Addr,
    pub preferred_port: u16,
    pub discovery_ports: Vec<u16>,
    pub io_timeout: Duration,
    pub keepalive_interval: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            library_name: "Reliure".into(),
            library_uuid: "reliure-library".into(),
            bind_ip: Ipv4Addr::UNSPECIFIED,
            preferred_port: 9090,
            discovery_ports: BROADCAST_PORTS.to_vec(),
            io_timeout: Duration::from_secs(30),
            keepalive_interval: Duration::from_secs(10),
        }
    }
}

/// One reader at a time, including while its handshake is in progress.
pub struct Server {
    config: ServerConfig,
    on_event: Arc<dyn Fn(DeviceEvent) + Send + Sync>,
    runtime: Option<Runtime>,
}

#[derive(Default)]
struct Shared {
    stopping: AtomicBool,
    session: Mutex<Option<Arc<Session>>>,
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        let session = self.session.lock().ok().and_then(|slot| slot.clone());
        if let Some(session) = session {
            session.close();
        }
    }
}

struct Runtime {
    port: u16,
    discovery_ports: Vec<u16>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shared.stop();
        for thread in self.threads.drain(..) {
            if thread.join().is_err() {
                log::warn!("a Calibre server thread stopped unexpectedly");
            }
        }
    }
}

impl Server {
    /// The callback runs on the session worker and should return promptly.
    pub fn new(
        config: ServerConfig,
        on_event: impl Fn(DeviceEvent) + Send + Sync + 'static,
    ) -> Self {
        Self {
            config,
            on_event: Arc::new(on_event),
            runtime: None,
        }
    }

    pub fn start(&mut self) -> Result<()> {
        if self.running() {
            return Ok(());
        }
        self.stop();
        let config = &self.config;
        ensure!(
            !config.io_timeout.is_zero(),
            "Calibre I/O timeout must be positive"
        );
        ensure!(
            !config.keepalive_interval.is_zero(),
            "Calibre keepalive interval must be positive"
        );
        let listener = TcpListener::bind(SocketAddrV4::new(config.bind_ip, config.preferred_port))
            .or_else(|_| TcpListener::bind(SocketAddrV4::new(config.bind_ip, 0)))
            .context("binding the Calibre TCP listener")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let mut runtime = Runtime {
            port,
            discovery_ports: Vec::new(),
            shared: Arc::default(),
            threads: Vec::new(),
        };
        let reply = Arc::<str>::from(announce_reply(&hostname(), port));
        for &discovery in &config.discovery_ports {
            let socket =
                UdpSocket::bind(SocketAddrV4::new(config.bind_ip, discovery)).and_then(|socket| {
                    socket.set_read_timeout(Some(DISCOVERY_TIMEOUT))?;
                    socket.set_write_timeout(Some(DISCOVERY_TIMEOUT))?;
                    Ok(socket)
                });
            let socket = match socket {
                Ok(socket) => socket,
                Err(error) => {
                    log::debug!("Calibre discovery UDP port {discovery} unavailable: {error}");
                    continue;
                }
            };
            runtime.discovery_ports.push(socket.local_addr()?.port());
            let shared = runtime.shared.clone();
            let reply = reply.clone();
            runtime.threads.push(
                thread::Builder::new()
                    .name("calibre-udp".into())
                    .spawn(move || serve_udp(socket, &reply, &shared))?,
            );
        }

        let (send, receive) = mpsc::channel();
        let shared = runtime.shared.clone();
        let events = self.on_event.clone();
        let session_config = config.clone();
        runtime.threads.push(
            thread::Builder::new()
                .name("calibre-session".into())
                .spawn(move || run_sessions(receive, &session_config, &shared, events.as_ref()))?,
        );

        let shared = runtime.shared.clone();
        let timeout = config.io_timeout;
        runtime.threads.push(
            thread::Builder::new()
                .name("calibre-accept".into())
                .spawn(move || accept(listener, &shared, &send, timeout))?,
        );
        self.runtime = Some(runtime);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.runtime = None;
    }

    pub fn running(&self) -> bool {
        self.runtime
            .as_ref()
            .is_some_and(|runtime| !runtime.shared.stopping())
    }

    pub fn port(&self) -> u16 {
        self.runtime
            .as_ref()
            .filter(|runtime| !runtime.shared.stopping())
            .map_or(0, |runtime| runtime.port)
    }

    pub fn discovery_ports(&self) -> &[u16] {
        self.runtime
            .as_ref()
            .filter(|runtime| !runtime.shared.stopping())
            .map_or(&[], |runtime| runtime.discovery_ports.as_slice())
    }

    pub fn session(&self) -> Option<Arc<Session>> {
        let runtime = self
            .runtime
            .as_ref()
            .filter(|runtime| !runtime.shared.stopping())?;
        runtime
            .shared
            .session
            .lock()
            .ok()?
            .as_ref()
            .filter(|session| session.is_open() && session.device_info().is_some())
            .cloned()
    }

    pub fn device_name(&self) -> Option<String> {
        self.session()?.device_info().map(|info| info.name.clone())
    }
}

fn announce_reply(host: &str, port: u16) -> String {
    format!("{CLIENT} (on {host});,{port}")
}

fn hostname() -> String {
    Command::new("hostname")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|name| {
            let first = name.trim().split('.').next().unwrap_or_default();
            (!first.is_empty()).then(|| first.to_owned())
        })
        .unwrap_or_else(|| "reliure".into())
}

fn serve_udp(socket: UdpSocket, reply: &str, shared: &Shared) {
    let mut buffer = [0; 1024];
    while !shared.stopping() {
        match socket.recv_from(&mut buffer) {
            Ok((_, peer)) if !shared.stopping() => {
                let _ = socket.send_to(reply.as_bytes(), peer);
            }
            Ok(_) => break,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => {
                log::debug!("Calibre discovery stopped: {error}");
                break;
            }
        }
    }
}

fn accept(
    listener: TcpListener,
    shared: &Shared,
    send: &mpsc::Sender<Arc<Session>>,
    timeout: Duration,
) {
    while !shared.stopping() {
        let socket = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(POLL);
                continue;
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                ) =>
            {
                continue;
            }
            Err(error) => {
                log::warn!("Calibre listener stopped: {error}");
                shared.stop();
                return;
            }
        };
        let Ok(mut slot) = shared.session.lock() else {
            break;
        };
        if slot.is_some() || shared.stopping() {
            continue;
        }
        match Session::new(socket, timeout) {
            Ok(session) => {
                let session = Arc::new(session);
                *slot = Some(session.clone());
                if send.send(session).is_err() {
                    *slot = None;
                    break;
                }
            }
            Err(error) => log::debug!("cannot prepare Calibre connection: {error:#}"),
        }
    }
}

fn run_sessions(
    receive: mpsc::Receiver<Arc<Session>>,
    config: &ServerConfig,
    shared: &Shared,
    on_event: &(dyn Fn(DeviceEvent) + Send + Sync),
) {
    while !shared.stopping() {
        let session = match receive.recv_timeout(SESSION_POLL) {
            Ok(session) => session,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        match session.negotiate(&config.library_name, &config.library_uuid) {
            Ok(()) => {
                let name = session
                    .device_info()
                    .filter(|_| session.is_open() && !shared.stopping())
                    .map(|info| info.name.clone());
                if let Some(name) = name {
                    on_event(DeviceEvent::Connected(name));
                    keepalive(&session, config.keepalive_interval, shared);
                    clear_session(shared, &session);
                    on_event(DeviceEvent::Disconnected);
                    continue;
                }
            }
            Err(error) if !shared.stopping() => log::debug!("Calibre handshake failed: {error:#}"),
            Err(_) => {}
        }
        clear_session(shared, &session);
    }
}

fn keepalive(session: &Session, interval: Duration, shared: &Shared) {
    let mut last = Instant::now();
    while session.is_open() && !shared.stopping() {
        let until_ping = interval.saturating_sub(last.elapsed());
        if until_ping.is_zero() {
            if let Err(error) = session.noop() {
                log::debug!("Calibre keepalive ended: {error:#}");
                break;
            }
            last = Instant::now();
        } else {
            thread::sleep(until_ping.min(SESSION_POLL));
        }
    }
}

fn clear_session(shared: &Shared, session: &Arc<Session>) {
    if shared.stopping() {
        session.close();
    } else {
        session.abort();
    }
    if let Ok(mut slot) = shared.session.lock()
        && slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, session))
    {
        *slot = None;
    }
}
