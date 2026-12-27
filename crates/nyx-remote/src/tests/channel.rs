//! The handshake and the messages through it, without a server.

use std::io::{self, Cursor};
use std::thread;

use super::raw::{nobody, pipe};
use crate::frame;
use crate::limits::{MAX_FIRST, MAX_MESSAGE};
use crate::noise::{self, Failure};
use crate::preamble::{self, Purpose, Status, Unread};
use crate::seal::{Opener, Sealer};
use crate::spake;

type Ends = (Sealer, Opener);

/// A handshake where each side has its own key and preamble.
fn shake(phone: ([u8; 32], Vec<u8>), mac: ([u8; 32], Vec<u8>)) -> (Result<Ends, Failure>, Result<Ends, Failure>) {
    let (mut near, mut far) = pipe();
    let phone = thread::spawn(move || noise::call(&mut near, &phone.0, &phone.1));
    let mac = match noise::hear(&mut far, &mac.0, &mac.1) {
        Ok(proved) => proved.answer(&mut far),
        Err(failure) => {
            noise::refuse(&mut far).unwrap();
            Err(failure)
        }
    };
    (phone.join().unwrap(), mac)
}

/// What sends on one side, and what receives on the other.
pub(super) fn channel() -> (Sealer, Opener) {
    let end = || ([1; 32], Purpose::Pair.preamble());
    let (phone, mac) = shake(end(), end());
    (phone.unwrap().0, mac.unwrap().1)
}

fn sealed(sealer: &mut Sealer, message: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    sealer.send(&mut bytes, message).unwrap();
    bytes
}

fn open(opener: &mut Opener, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut from = Cursor::new(bytes);
    let message = opener.message(|body| frame::read(&mut from, body))?;
    assert_eq!(from.position(), bytes.len() as u64, "all of it is one message");
    Ok(message)
}

/// The first frame in `bytes`, and what is after it.
fn cut(bytes: &[u8]) -> (&[u8], &[u8]) {
    bytes.split_at(2 + usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
}

#[test]
fn a_message_of_any_length_arrives_as_it_was() {
    let (mut sealer, mut opener) = channel();
    opener.trust();
    // A part has room for 65519 bytes, 4 of them for the length at the start.
    for length in [0, 1, 65_514, 65_515, 65_516, 65_519, 131_034, 131_035, 300_000] {
        let message: Vec<u8> = (0..length).map(|i| (i % 251) as u8).collect();
        let bytes = sealed(&mut sealer, &message);
        let parts = (4 + length as usize).div_ceil(65_519);
        assert_eq!(bytes.len(), 4 + length as usize + parts * (2 + 16), "{length}");
        assert_eq!(open(&mut opener, &bytes).unwrap(), message, "{length}");
    }
}

#[test]
fn a_message_that_is_too_long_is_neither_sent_nor_taken() {
    let (mut sealer, mut opener) = channel();
    let mut nothing = Vec::new();
    assert!(sealer.send(&mut nothing, &vec![0; MAX_MESSAGE + 1]).is_err());
    assert!(nothing.is_empty());
    // Before the other side is known, much less is too long. The first part
    // says how long it is, and no more is read.
    assert_eq!(open(&mut opener, &sealed(&mut sealer, &[5; MAX_FIRST])).unwrap().len(), MAX_FIRST);
    let long = sealed(&mut sealer, &vec![5; 100_000]);
    let error = open(&mut opener, cut(&long).0).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn a_part_that_is_changed_or_missing_or_comes_twice_does_not_open() {
    let (mut sealer, mut opener) = channel();
    let mut bytes = sealed(&mut sealer, b"yes");
    *bytes.last_mut().unwrap() ^= 1;
    assert!(open(&mut opener, &bytes).is_err());

    let (mut sealer, mut opener) = channel();
    let bytes = sealed(&mut sealer, b"yes");
    assert_eq!(open(&mut opener, &bytes).unwrap(), b"yes");
    assert!(open(&mut opener, &bytes).is_err());

    let (mut sealer, mut opener) = channel();
    sealed(&mut sealer, b"never arrives");
    assert!(open(&mut opener, &sealed(&mut sealer, b"yes")).is_err());

    // The second part of one message is not the start of another.
    let (mut sealer, mut opener) = channel();
    opener.trust();
    let long = sealed(&mut sealer, &vec![0; 100_000]);
    assert!(open(&mut opener, cut(&long).1).is_err());
}

/// What only somebody with the key could send, and no client of ours does.
#[test]
fn a_message_that_is_put_together_wrong_is_refused() {
    let refused = |parts: &[&[u8]]| {
        let (mut sealer, mut opener) = channel();
        opener.trust();
        let mut bytes = Vec::new();
        parts.iter().for_each(|part| sealer.part(&mut bytes, part).unwrap());
        open(&mut opener, &bytes).unwrap_err()
    };
    let bad: [&[&[u8]]; 6] = [
        &[b""],
        &[b"\0\0\0"],
        &[b"\0\0\0\x03yes!"],
        &[b"\0\0\0\x04yes", b""],
        &[b"\0\0\0\x04yes", b"!!"],
        &[b"\xff\xff\xff\xffyes"],
    ];
    for parts in bad {
        assert_eq!(refused(parts).kind(), io::ErrorKind::InvalidData, "{parts:?}");
    }
    // The end of the connection in the middle of a message is no message.
    assert_eq!(refused(&[b"\0\0\0\x04yes"]).kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn both_sides_need_the_same_key_and_the_same_preamble() {
    let session = Purpose::Session(nobody()).preamble();
    let good = shake(([1; 32], session.clone()), ([1; 32], session.clone()));
    assert!(good.0.is_ok() && good.1.is_ok());
    let mut other = session.clone();
    *other.last_mut().unwrap() ^= 1;
    for mac in [([2; 32], session.clone()), ([1; 32], other), ([1; 32], Purpose::Pair.preamble())] {
        let (phone, mac) = shake(([1; 32], session.clone()), mac);
        assert!(matches!(phone, Err(Failure::Key)));
        assert!(matches!(mac, Err(Failure::Key)));
    }
}

#[test]
fn only_the_same_code_makes_the_same_key() {
    let exchange = |typed: &str, shown: &str| {
        let (phone, to_mac) = spake::phone(typed);
        let (mac, to_phone) = spake::mac(shown);
        assert_eq!((to_mac.len(), to_phone.len()), (33, 33));
        (phone.key(&to_phone).unwrap(), mac.key(&to_mac).unwrap())
    };
    let (phone, mac) = exchange("ABC23Z", "ABC23Z");
    assert_eq!(phone, mac);
    assert_ne!(exchange("ABC23Z", "ABC23Z").0, phone, "each time another");
    let (phone, mac) = exchange("ABC23Y", "ABC23Z");
    assert_ne!(phone, mac);
    // What is no message of the other side is refused: nothing, too much, and
    // one's own sent back.
    let (state, own) = spake::mac("ABC23Z");
    assert!(state.key(&own).is_none());
    assert!(spake::mac("ABC23Z").0.key(&[]).is_none());
    assert!(spake::mac("ABC23Z").0.key(&[0x41; 34]).is_none());
}

#[test]
fn a_preamble_is_read_as_it_was_written_and_nothing_else_is() {
    let read = |bytes: &[u8]| preamble::read(&mut Cursor::new(bytes));
    for purpose in [Purpose::Pair, Purpose::Session(nobody())] {
        assert_eq!(read(&purpose.preamble()).unwrap(), purpose);
    }
    assert_eq!(Purpose::Pair.preamble(), b"NYXR\x01\x01");
    assert_eq!(Purpose::Session(nobody()).preamble(), [b"NYXR\x01\x02".as_slice(), &[7; 16]].concat());
    // Of another version only the first five bytes are looked at.
    assert!(matches!(read(b"NYXR\x02"), Err(Unread::Version)));
    for bad in [b"GET / HTTP/1.1\r\n".as_slice(), b"", b"NYXR", b"NYXR\x01", b"NYXR\x01\x03", b"NYXR\x01\x02short"] {
        assert!(matches!(read(bad), Err(Unread::Stranger)), "{bad:?}");
    }
    assert_eq!(Status::from_byte(3), Some(Status::Busy));
    assert_eq!(Status::from_byte(5), None);
}
