use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use reliure_core::calibre::protocol::{Message, Opcode, Payload, op, read_message, write_message};
use reliure_core::calibre::{DeviceEvent, Server, ServerConfig, Session};
use reliure_core::models::{Author, Book, Contribution, Series, Tag};
use serde_json::{Value, json};

const IO: Duration = Duration::from_secs(3);

fn object(value: Value) -> Payload {
    value.as_object().unwrap().clone()
}

#[test]
fn frames_match_calibre_and_count_bytes() {
    let mut buffer = Vec::new();
    write_message(&mut buffer, op::NOOP, &object(json!({"count": 3}))).unwrap();
    assert_eq!(buffer, br#"16[12,{"count":3}]"#);
    write_message(
        &mut buffer,
        op::SEND_BOOK,
        &object(json!({"lpath": "Été/📚.epub", "length": 42})),
    )
    .unwrap();
    let second = &buffer[16 + 2..];
    let digits = second.iter().position(|byte| *byte == b'[').unwrap();
    assert_eq!(
        std::str::from_utf8(&second[..digits])
            .unwrap()
            .parse::<usize>()
            .unwrap(),
        second.len() - digits
    );
    let mut stream = BufReader::new(&buffer[..]);
    assert_eq!(read_message(&mut stream).unwrap().op, op::NOOP);
    let second = read_message(&mut stream).unwrap();
    assert_eq!(second.op, op::SEND_BOOK);
    assert_eq!(second.payload["lpath"], "Été/📚.epub");
    assert_eq!(second.payload["length"], 42);
    let raw = br#"28[0,{"versionOK":true,"x":1}]"#;
    let message = read_message(&mut &raw[..]).unwrap();
    assert_eq!(message.op, op::OK);
    assert_eq!(message.payload["versionOK"], true);
}

#[test]
fn framing_rejects_malformed_and_oversized_messages() {
    for raw in [
        "nonsense",
        "[0,{}]",
        "99999999[",
        "000000000[0,{}]",
        "6[0,{",
        "3[0]",
        "7[0,7]xx",
    ] {
        assert!(read_message(&mut raw.as_bytes()).is_err(), "{raw}");
    }
}

struct Peer {
    socket: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Peer {
    fn new(socket: TcpStream) -> Self {
        socket.set_read_timeout(Some(IO)).unwrap();
        socket.set_write_timeout(Some(IO)).unwrap();
        let reader = BufReader::new(socket.try_clone().unwrap());
        Self { socket, reader }
    }

    fn receive(&mut self, opcode: Opcode) -> Message {
        let received = read_message(&mut self.reader).unwrap();
        assert_eq!(received.op, opcode);
        received
    }

    fn reply(&mut self, opcode: Opcode, data: Value) {
        write_message(&mut self.socket, opcode, &object(data)).unwrap();
    }

    fn handshake(&mut self, can_acknowledge: bool) {
        let init = self.receive(op::GET_INITIALIZATION_INFO);
        assert_eq!(init.payload["serverProtocolVersion"], 1);
        assert_eq!(init.payload["validExtensions"], json!(["epub", "pdf"]));
        assert_eq!(init.payload["currentLibraryName"], "Bibliothèque");
        assert_eq!(init.payload["currentLibraryUUID"], "test-library");
        assert_eq!(init.payload["canSupportLpathChanges"], true);
        self.finish_handshake(can_acknowledge);
    }

    fn finish_handshake(&mut self, can_acknowledge: bool) {
        self.reply(op::OK, json!({
            "versionOK": true, "maxBookContentPacketLen": 8192, "canSendOkToSendbook": can_acknowledge
        }));
        self.receive(op::GET_DEVICE_INFORMATION);
        let device = json!({"device_name": "KOReader Sim", "device_store_uuid": "test"});
        self.reply(op::OK, json!({"device_info": device}));
        assert_eq!(
            self.receive(op::SET_CALIBRE_DEVICE_INFO).payload,
            object(device)
        );
        self.reply(op::OK, json!({}));
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        let mut bytes = vec![0; count];
        self.reader.read_exact(&mut bytes).unwrap();
        bytes
    }
}

fn pair() -> (TcpStream, Peer) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let device = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    (stream, Peer::new(device))
}

fn session(stream: TcpStream) -> Session {
    Session::handshake(stream, "Bibliothèque", "test-library", IO).unwrap()
}

#[test]
fn send_book_and_inventory_with_negotiated_path() {
    let (stream, mut peer) = pair();
    let device = thread::spawn(move || {
        peer.handshake(true);
        let send = peer.receive(op::SEND_BOOK);
        assert_eq!(send.payload["lpath"], "Le Guin/Étoiles.epub");
        assert_eq!(send.payload["thisBook"], 1);
        assert_eq!(send.payload["totalBooks"], 2);
        assert_eq!(send.payload["wantsSendOkToSendbook"], true);
        let meta = &send.payload["metadata"];
        assert_eq!(meta["title"], "Étoiles & Lune");
        assert_eq!(meta["authors"], json!(["Ursula K. Le Guin"]));
        assert_eq!(meta["languages"], json!(["fr"]));
        assert_eq!(meta["tags"], json!(["SF"]));
        assert_eq!(meta["series"], "Cycle");
        assert_eq!(meta["series_index"], 4.5);
        assert_eq!(meta["uuid"], "9780000000001");
        assert_eq!(meta["author_sort"], "Le Guin, Ursula K.");
        assert_eq!(meta["last_modified"], "2026-12-21T18:00:00+00:00");
        assert_eq!(meta["lpath"], send.payload["lpath"]);
        assert_eq!(meta["size"], send.payload["length"]);
        peer.reply(op::OK, json!({"lpath": "Cycle/04 Étoiles.epub"}));
        assert_eq!(peer.bytes(4), b"epub");
        let send = peer.receive(op::SEND_BOOK);
        assert_eq!(send.payload["lpath"], ".reliure");
        assert_eq!(send.payload["metadata"]["uuid"], "reliure-inventory");
        peer.reply(op::OK, json!({}));
        assert_eq!(peer.bytes(2), b"{}");
        assert_eq!(peer.receive(op::NOOP).payload["ejecting"], true);
    });
    let session = session(stream);
    let info = session.device_info().unwrap();
    assert_eq!(info.name, "KOReader Sim");
    assert_eq!(info.max_packet, 8192);
    assert!(info.can_acknowledge_send);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    std::fs::write(&path, b"epub").unwrap();
    let book = Book {
        id: 7,
        title: "Étoiles & Lune".into(),
        authors: vec![Contribution {
            author: Author {
                name: "Ursula K. Le Guin".into(),
                sort_name: "Le Guin, Ursula K.".into(),
                ..Author::default()
            },
            ..Contribution::default()
        }],
        series: Some(Series {
            name: "Cycle".into(),
            ..Series::default()
        }),
        series_index: Some(4.5),
        isbn: "9780000000001".into(),
        tags: vec![Tag {
            name: "SF".into(),
            ..Tag::default()
        }],
        language: "fr".into(),
        updated_at: "2026-12-21T18:00:00.123Z".parse().unwrap(),
        ..Book::default()
    };
    assert_eq!(
        session
            .send_book(&book, &path, "Le Guin/Étoiles.epub", 1, 2)
            .unwrap(),
        "Cycle/04 Étoiles.epub"
    );
    std::fs::write(&path, b"{}").unwrap();
    assert_eq!(
        session.send_file(&path, ".reliure", None, 2, 2).unwrap(),
        ".reliure"
    );
    session.close();
    device.join().unwrap();
}

#[test]
fn legacy_device_receives_data_without_an_acknowledgement() {
    let (stream, mut peer) = pair();
    let device = thread::spawn(move || {
        peer.handshake(false);
        let send = peer.receive(op::SEND_BOOK);
        assert_eq!(send.payload["wantsSendOkToSendbook"], false);
        assert_eq!(send.payload["metadata"]["uuid"], "reliure-7");
        assert_eq!(send.payload["metadata"]["authors"], json!(["Unknown"]));
        assert_eq!(peer.bytes(4), b"epub");
    });
    let session = session(stream);
    let path = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(path.path(), b"epub").unwrap();
    session
        .send_book(
            &Book {
                id: 7,
                ..Book::default()
            },
            path.path(),
            "One.epub",
            1,
            1,
        )
        .unwrap();
    device.join().unwrap();
}

#[test]
fn get_file_handles_absence_and_drains_an_oversized_reply() {
    let (stream, mut peer) = pair();
    let device = thread::spawn(move || {
        peer.handshake(true);
        for expected in [".reliure", "missing.epub", "large.epub", ".reliure"] {
            let request = peer.receive(op::GET_BOOK_FILE_SEGMENT);
            assert_eq!(request.payload["lpath"], expected);
            assert_eq!(request.payload["position"], 0);
            assert_eq!(request.payload["canStreamBinary"], true);
            match expected {
                ".reliure" => {
                    peer.reply(op::OK, json!({"fileLength": 2}));
                    peer.socket.write_all(b"{}").unwrap();
                }
                "missing.epub" => peer.reply(op::NOOP, json!({})),
                _ => {
                    let block = vec![0; 64 * 1024];
                    peer.reply(op::OK, json!({"fileLength": 257 * block.len()}));
                    for _ in 0..257 {
                        peer.socket.write_all(&block).unwrap();
                    }
                }
            }
        }
    });
    let session = session(stream);
    assert_eq!(session.get_file(".reliure").unwrap().unwrap(), b"{}");
    assert!(session.get_file("missing.epub").unwrap().is_none());
    assert!(
        session
            .get_file("large.epub")
            .unwrap_err()
            .to_string()
            .contains("16 MiB")
    );
    assert_eq!(session.get_file(".reliure").unwrap().unwrap(), b"{}");
    device.join().unwrap();
}

#[test]
fn send_rejection_keeps_the_session_usable() {
    let (stream, mut peer) = pair();
    let device = thread::spawn(move || {
        peer.handshake(true);
        peer.receive(op::SEND_BOOK);
        peer.reply(op::ERROR, json!({"message": "disk full"}));
        peer.receive(op::NOOP);
        peer.reply(op::OK, json!({}));
    });
    let session = session(stream);
    let file = tempfile::NamedTempFile::new().unwrap();
    assert!(
        session
            .send_file(file.path(), "test.epub", None, 1, 1)
            .unwrap_err()
            .to_string()
            .contains("disk full")
    );
    assert!(session.is_open());
    session.noop().unwrap();
    device.join().unwrap();
}

#[test]
fn file_size_change_closes_the_session_without_sending_excess_bytes() {
    let (stream, mut peer) = pair();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), b"epub").unwrap();
    let path = file.path().to_owned();
    let device = thread::spawn(move || {
        peer.handshake(true);
        let request = peer.receive(op::SEND_BOOK);
        assert_eq!(request.payload["length"], 4);
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(b"excess")
            .unwrap();
        peer.reply(op::OK, json!({}));
        assert_eq!(peer.bytes(4), b"epub");
        assert!(peer.reader.fill_buf().unwrap().is_empty());
    });
    let session = session(stream);
    let error = session
        .send_file(file.path(), "test.epub", None, 1, 1)
        .unwrap_err();
    assert!(error.to_string().contains("file size changed"));
    assert!(!session.is_open());
    device.join().unwrap();
}

#[test]
fn disconnect_mid_transfer_closes_the_session() {
    let (stream, mut peer) = pair();
    let device = thread::spawn(move || {
        peer.handshake(true);
        peer.receive(op::SEND_BOOK);
        peer.reply(op::OK, json!({}));
        let _ = peer.bytes(1);
        peer.socket.shutdown(Shutdown::Both).unwrap();
    });
    let session = session(stream);
    let file = tempfile::NamedTempFile::new().unwrap();
    file.as_file().set_len(16 << 20).unwrap();
    assert!(
        session
            .send_file(file.path(), "test.epub", None, 1, 1)
            .is_err()
    );
    assert!(!session.is_open());
    device.join().unwrap();
}

#[test]
fn noop_cannot_interleave_with_send() {
    let (stream, mut peer) = pair();
    let (ready, waiting) = mpsc::channel();
    let (attempting, attempt) = mpsc::channel();
    let device = thread::spawn(move || {
        peer.handshake(true);
        peer.receive(op::SEND_BOOK);
        ready.send(()).unwrap();
        attempt.recv_timeout(IO).unwrap();
        peer.socket
            .set_read_timeout(Some(Duration::from_millis(80)))
            .unwrap();
        let error = peer.reader.fill_buf().unwrap_err();
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ));
        peer.socket.set_read_timeout(Some(IO)).unwrap();
        peer.reply(op::OK, json!({}));
        assert_eq!(peer.bytes(4), b"epub");
        peer.receive(op::NOOP);
        peer.reply(op::OK, json!({}));
    });
    let session = Arc::new(session(stream));
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), b"epub").unwrap();
    let sending = session.clone();
    let path = file.path().to_owned();
    let send = thread::spawn(move || sending.send_file(&path, "test.epub", None, 1, 1).unwrap());
    waiting.recv_timeout(IO).unwrap();
    attempting.send(()).unwrap();
    session.noop().unwrap();
    send.join().unwrap();
    device.join().unwrap();
}

fn config() -> ServerConfig {
    ServerConfig {
        library_name: "Bibliothèque".into(),
        library_uuid: "test-library".into(),
        bind_ip: Ipv4Addr::LOCALHOST,
        preferred_port: 0,
        discovery_ports: Vec::new(),
        ..ServerConfig::default()
    }
}

#[test]
fn announces_tcp_port_and_skips_an_occupied_udp_port() {
    let occupied_tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let occupied_udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let preferred = occupied_tcp.local_addr().unwrap().port();
    let mut server = Server::new(
        ServerConfig {
            preferred_port: preferred,
            discovery_ports: vec![occupied_udp.local_addr().unwrap().port(), 0],
            ..config()
        },
        |_| {},
    );
    server.start().unwrap();
    assert!(server.running());
    assert_ne!(server.port(), preferred);
    assert_eq!(server.discovery_ports().len(), 1);
    let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    client.set_read_timeout(Some(IO)).unwrap();
    client
        .send_to(b"hello", (Ipv4Addr::LOCALHOST, server.discovery_ports()[0]))
        .unwrap();
    let mut bytes = [0; 512];
    let (length, _) = client.recv_from(&mut bytes).unwrap();
    let reply = std::str::from_utf8(&bytes[..length]).unwrap();
    assert!(reply.starts_with("calibre wireless device client (on "));
    assert!(reply.ends_with(&format!(");,{}", server.port())));
    assert!(server.device_name().is_none());
    server.stop();
    assert!(!server.running());
    assert_eq!(server.port(), 0);
}

#[test]
fn server_start_and_stop_are_idempotent_over_ten_cycles() {
    let mut server = Server::new(config(), |_| {});
    for _ in 0..10 {
        server.start().unwrap();
        let port = server.port();
        assert!(port > 0);
        server.start().unwrap();
        assert_eq!(server.port(), port);
        server.stop();
        server.stop();
        assert!(server.session().is_none());
        assert!(!server.running());
        assert_eq!(server.port(), 0);
    }
}

#[test]
fn server_refuses_a_second_device_and_detects_a_disconnection() {
    let (send, events) = mpsc::channel();
    let mut server = Server::new(
        ServerConfig {
            keepalive_interval: Duration::from_millis(100),
            ..config()
        },
        move |event| send.send(event).unwrap(),
    );
    server.start().unwrap();
    let mut peer = Peer::new(TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap());
    peer.receive(op::GET_INITIALIZATION_INFO);
    let mut second = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
    second.set_read_timeout(Some(IO)).unwrap();
    assert!(match second.read(&mut [0]) {
        Ok(0) => true,
        Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
        _ => false,
    });
    peer.finish_handshake(true);
    assert_eq!(
        events.recv_timeout(IO).unwrap(),
        DeviceEvent::Connected("KOReader Sim".into())
    );
    assert_eq!(server.device_name().as_deref(), Some("KOReader Sim"));
    assert!(peer.receive(op::NOOP).payload.is_empty());
    peer.reply(op::OK, json!({}));
    peer.socket.shutdown(Shutdown::Both).unwrap();
    assert_eq!(events.recv_timeout(IO).unwrap(), DeviceEvent::Disconnected);
    assert!(server.session().is_none());
    server.stop();
}

#[test]
fn silent_device_times_out_and_stop_interrupts_a_pending_handshake() {
    let (stream, mut peer) = pair();
    let handshake = thread::spawn(move || {
        Session::handshake(
            stream,
            "Bibliothèque",
            "test-library",
            Duration::from_millis(100),
        )
    });
    peer.receive(op::GET_INITIALIZATION_INFO);
    assert!(handshake.join().unwrap().is_err());
    assert!(peer.reader.fill_buf().unwrap().is_empty());

    let mut server = Server::new(config(), |_| {});
    server.start().unwrap();
    let mut peer = Peer::new(TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap());
    peer.receive(op::GET_INITIALIZATION_INFO);
    let start = Instant::now();
    server.stop();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(peer.reader.fill_buf().unwrap().is_empty());
}

#[test]
fn server_stop_ejects_the_idle_device_and_emits_disconnect_once() {
    let (send, events) = mpsc::channel();
    let mut server = Server::new(config(), move |event| send.send(event).unwrap());
    server.start().unwrap();
    let mut peer = Peer::new(TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap());
    peer.handshake(true);
    assert_eq!(
        events.recv_timeout(IO).unwrap(),
        DeviceEvent::Connected("KOReader Sim".into())
    );
    server.stop();
    assert_eq!(peer.receive(op::NOOP).payload["ejecting"], true);
    assert!(peer.reader.fill_buf().unwrap().is_empty());
    assert_eq!(events.recv_timeout(IO).unwrap(), DeviceEvent::Disconnected);
    server.stop();
    assert!(events.try_recv().is_err());
}
