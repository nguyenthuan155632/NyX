//! The socket against a small service on this Mac. Nothing leaves it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::Key;
use crate::base64;
use crate::socket::{Socket, SocketEvent};

const WAIT: Duration = Duration::from_secs(10);

unsafe extern "C" {
    /// Of CommonCrypto, which every program on macOS has.
    fn CC_SHA1(data: *const u8, len: u32, digest: *mut u8) -> *mut u8;
}

/// Answers one connection with `answer`, and gives its address.
fn serve(answer: impl FnOnce(TcpStream) + Send + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/?a=1", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        answer(stream);
    });
    (url, thread)
}

fn open(url: &str) -> (Socket, Receiver<SocketEvent>) {
    let (to, events) = channel();
    let socket = Socket::open(url, &Key::new("sk_test").unwrap(), move |event| {
        let _ = to.send(event);
    });
    (socket.expect("a valid address"), events)
}

/// Why it closed, and whether for the key.
fn closed(events: &Receiver<SocketEvent>) -> (String, bool) {
    match events.recv_timeout(WAIT).expect("an event") {
        SocketEvent::Closed { why, key_refused } => (why, key_refused),
        other => panic!("{other:?}"),
    }
}

/// Reads the request up to its blank line.
fn request(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

/// Agrees to be a WebSocket (RFC 6455, section 4.2.2). Gives the request.
fn upgrade(stream: &mut TcpStream) -> String {
    let head = request(stream);
    let nonce = head
        .lines()
        .find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key")))
        .expect("a nonce")
        .1;
    let text = format!("{nonce}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let mut digest = [0; 20];
    // SAFETY: the length is that of the text, and a digest has 20 bytes.
    unsafe {
        CC_SHA1(text.as_ptr(), text.len() as u32, digest.as_mut_ptr());
    }
    let accept = base64::encode(&digest);
    write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    )
    .unwrap();
    head
}

/// Reads one short frame, which a client always masks.
fn frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut head = [0; 6];
    stream.read_exact(&mut head).unwrap();
    let mut body = vec![0; usize::from(head[1] & 127)];
    stream.read_exact(&mut body).unwrap();
    for (i, byte) in body.iter_mut().enumerate() {
        *byte ^= head[2 + i % 4];
    }
    (head[0] & 15, body)
}

fn send(stream: &mut TcpStream, opcode: u8, body: &[u8]) {
    stream.write_all(&[0x80 | opcode, body.len() as u8]).unwrap();
    stream.write_all(body).unwrap();
}

#[test]
fn text_both_ways_and_a_close_with_a_reason() {
    let (url, service) = serve(|mut stream| {
        let head = upgrade(&mut stream).to_lowercase();
        assert!(head.contains("xi-api-key: sk_test\r\n"));
        assert_eq!(frame(&mut stream), (1, "chào".into()));
        send(&mut stream, 1, b"one");
        send(&mut stream, 1, b"two sk_test");
        send(&mut stream, 8, &[&1008u16.to_be_bytes()[..], b"no sk_test"].concat());
        let _ = stream.read(&mut [0; 16]);
    });
    let (socket, events) = open(&url);
    // Sent before the connection is there: it waits.
    socket.send("chào");
    assert_eq!(events.recv_timeout(WAIT).unwrap(), SocketEvent::Text("one".into()));
    assert_eq!(events.recv_timeout(WAIT).unwrap(), SocketEvent::Text("two [key]".into()));
    let why = "the service closed the connection: no [key] (1008)";
    assert_eq!(closed(&events), (why.into(), false));
    service.join().unwrap();
}

#[test]
fn refused_with_a_status() {
    for (status, for_the_key) in [(403, true), (500, false)] {
        let (url, service) = serve(move |mut stream| {
            request(&mut stream);
            write!(stream, "HTTP/1.1 {status} No\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let (_socket, events) = open(&url);
        let why = format!("the service refused the connection: HTTP {status}");
        assert_eq!(closed(&events), (why, for_the_key));
        service.join().unwrap();
    }
}

#[test]
fn nobody_there() {
    // A port that was free a moment ago.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (_socket, events) = open(&format!("ws://127.0.0.1:{port}/"));
    let (why, key_refused) = closed(&events);
    assert!(why.contains("NSURLErrorDomain") && !key_refused, "{why}");
}

#[test]
fn dropping_says_goodbye_and_reports_nothing() {
    let (url, service) = serve(|mut stream| {
        upgrade(&mut stream);
        send(&mut stream, 1, b"hello");
        assert_eq!(frame(&mut stream), (8, 1000u16.to_be_bytes().into()));
    });
    let (socket, events) = open(&url);
    assert_eq!(events.recv_timeout(WAIT).unwrap(), SocketEvent::Text("hello".into()));
    drop(socket);
    service.join().unwrap();
    // Either the callback is gone, or it stays silent.
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
}
