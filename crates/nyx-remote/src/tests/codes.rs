//! The rules of the code, apart from any phone.

use std::time::{Duration, SystemTime};

use crate::limits::MAX_FAILURES;
use crate::server::Book;

const LIFE: Duration = Duration::from_secs(120);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + seconds)
}

#[test]
fn only_one_of_two_phones_at_once_is_let_in_with_a_code() {
    let mut book = Book::new(LIFE);
    assert!(book.attempt().is_none());
    book.open(at(0));
    let (one, two) = (book.attempt().unwrap(), book.attempt().unwrap());
    assert_eq!(one.code, two.code);
    assert!(book.settle(&one, true, at(1)));
    assert!(book.take_changed());
    assert!(!book.settle(&two, true, at(1)));
    assert!(!book.take_changed());
}

#[test]
fn more_tries_at_once_do_not_get_more_than_three() {
    let mut book = Book::new(LIFE);
    let code = book.open(at(0)).code;
    let mut tries: Vec<_> = (0..5).map(|_| book.attempt().unwrap()).collect();
    let right = tries.pop().unwrap();
    for (i, wrong) in tries.iter().enumerate() {
        assert!(!book.settle(wrong, false, at(1)));
        assert_eq!(book.take_changed(), i as u32 + 1 == MAX_FAILURES);
    }
    assert!(!book.settle(&right, true, at(1)), "the code is void by now");
    // The fourth, of the code before, does not count for the new one.
    assert_ne!(book.pairing().unwrap().code, code);
    for _ in 0..MAX_FAILURES - 1 {
        let attempt = book.attempt().unwrap();
        book.settle(&attempt, false, at(2));
    }
    assert!(!book.take_changed());
}

#[test]
fn a_code_is_good_to_the_end_of_its_time_and_no_longer() {
    let mut book = Book::new(LIFE);
    let first = book.open(at(0));
    book.refresh(at(119));
    assert_eq!(book.left(at(119)), Some(Duration::from_secs(1)));
    assert_eq!(book.pairing(), Some(first));
    assert!(!book.take_changed());
    let attempt = book.attempt().unwrap();
    book.refresh(at(120));
    assert!(book.take_changed());
    assert!(!book.settle(&attempt, true, at(120)));
    book.close();
    book.refresh(at(999));
    assert_eq!((book.pairing(), book.left(at(999))), (None, None));
    assert!(!book.take_changed());
}
