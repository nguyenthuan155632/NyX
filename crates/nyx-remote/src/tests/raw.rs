//! A client that does only what a test tells it, also what no phone should.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};

use super::mac::{LONG, Mac};
use crate::frame;
use crate::id::DeviceId;
use crate::noise;
use crate::preamble::Purpose;
use crate::seal::{Opener, Sealer};
use crate::wire::{self, FromMac};
use crate::Credentials;

/// The two ends of a connection that no server knows of.
pub(super) fn pipe() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (near, listener.accept().unwrap().0)
}

/// A connection where nothing was said yet.
pub(super) fn knock(mac: &Mac) -> TcpStream {
    let stream = TcpStream::connect(mac.addr()).unwrap();
    stream.set_read_timeout(Some(LONG)).unwrap();
    stream
}

/// Whether the Mac closed `stream`, with nothing more to read.
pub(super) fn gone(stream: &mut TcpStream) -> bool {
    match stream.read(&mut [0]) {
        Ok(read) => read == 0,
        Err(error) => error.kind() == io::ErrorKind::ConnectionReset,
    }
}

/// Send the preamble and take the status.
pub(super) fn ask(stream: &mut TcpStream, purpose: &Purpose) -> u8 {
    stream.write_all(&purpose.preamble()).unwrap();
    status(stream)
}

pub(super) fn status(stream: &mut TcpStream) -> u8 {
    let mut status = [0];
    stream.read_exact(&mut status).unwrap();
    status[0]
}

/// A stream that keeps what was written to it.
pub(super) struct Tape<'a> {
    pub stream: &'a mut TcpStream,
    pub written: Vec<u8>,
}

impl Read for Tape<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.stream.read(into)
    }
}

impl Write for Tape<'_> {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        self.written.extend(from);
        self.stream.write(from)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A phone with a channel that says what a test gives it.
pub(super) struct Raw {
    pub stream: TcpStream,
    sealer: Sealer,
    opener: Opener,
}

impl Raw {
    /// Up to where a phone would say hello.
    pub(super) fn connect(mac: &Mac, credentials: &Credentials) -> Self {
        let mut stream = knock(mac);
        let purpose = Purpose::Session(credentials.device_id);
        assert_eq!(ask(&mut stream, &purpose), 0);
        let (sealer, mut opener) = noise::call(&mut stream, &credentials.key.0, &purpose.preamble()).unwrap();
        opener.trust();
        Self { stream, sealer, opener }
    }

    /// The same, and hello said.
    pub(super) fn greeted(mac: &Mac, credentials: &Credentials) -> Self {
        let mut raw = Self::connect(mac, credentials);
        assert!(raw.ask(r#"{"t":"hello","id":1,"app":"raw","proto":1}"#).ok);
        raw
    }

    pub(super) fn send(&mut self, message: &str) {
        assert!(self.try_send(message));
    }

    /// Whether the Mac still takes something.
    pub(super) fn try_send(&mut self, message: &str) -> bool {
        self.try_send_bytes(message.as_bytes())
    }

    pub(super) fn try_send_bytes(&mut self, message: &[u8]) -> bool {
        self.sealer.send(&mut self.stream, message).is_ok()
    }

    /// `message` as it would be sent, which it is not.
    pub(super) fn sealed(&mut self, message: &[u8]) -> Vec<u8> {
        let mut sealed = Vec::new();
        self.sealer.send(&mut sealed, message).unwrap();
        sealed
    }

    pub(super) fn receive(&mut self) -> io::Result<Vec<u8>> {
        self.opener.message(|body| frame::read(&mut self.stream, body))
    }

    /// Send a request, and take the message after it as its reply.
    pub(super) fn ask(&mut self, message: &str) -> wire::Reply {
        self.send(message);
        match serde_json::from_slice(&self.receive().unwrap()).unwrap() {
            FromMac::Reply(numbered) => numbered.reply,
            other => panic!("no reply but {other:?}"),
        }
    }
}

/// An id that no Mac gave out.
pub(super) fn nobody() -> DeviceId {
    DeviceId([7; DeviceId::LENGTH])
}
