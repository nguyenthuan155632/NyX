use std::fs;

use super::*;
use crate::transcript::tests::Temp;

fn texts(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

/// Everything there is to read now, a call at a time.
fn drain(tail: &mut Tail, budget: usize) -> Batch {
    let mut all = Batch::default();
    loop {
        let batch = tail.poll(budget).unwrap();
        all.lines.extend(batch.lines);
        all.skipped += batch.skipped;
        all.restarted |= batch.restarted;
        if !batch.more {
            return all;
        }
    }
}

#[test]
fn only_whole_lines_are_given() {
    let file = Temp::new("whole", "{\"a\":1}\n\n{\"b\":2}\r\n{\"c\"");
    let mut tail = Tail::from_start(&file.0);
    let batch = tail.poll(1 << 20).unwrap();
    assert_eq!((texts(&batch.lines), batch.more, batch.restarted, batch.skipped), (vec!["{\"a\":1}", "{\"b\":2}"], false, false, 0));
    assert_eq!((batch.lines[0].offset, batch.lines[1].offset, tail.offset()), (0, 9, 18));
    // Nothing new: the line that is being written still waits.
    assert!(tail.poll(1 << 20).unwrap().lines.is_empty());
    file.append(":3}\n");
    let batch = tail.poll(1 << 20).unwrap();
    assert_eq!((texts(&batch.lines), batch.lines[0].offset), (vec!["{\"c\":3}"], 18));
    for line in &batch.lines {
        assert_eq!(read_at(&file.0, line.place()).unwrap(), line.text);
    }
}

#[test]
fn a_call_reads_no_more_than_it_is_told() {
    let lines: Vec<String> = (0..2_000).map(|i| format!("{{\"line\":{i}}}")).collect();
    let file = Temp::new("budget", &(lines.join("\n") + "\n"));
    let mut tail = Tail::from_start(&file.0);
    let first = tail.poll(1).unwrap();
    assert!(first.more && !first.lines.is_empty() && tail.offset() <= LEAST as u64, "the least is read, and no more");
    let rest = drain(&mut tail, LEAST);
    let all: Vec<&str> = texts(&first.lines).into_iter().chain(texts(&rest.lines)).collect();
    assert_eq!(all, lines.iter().map(String::as_str).collect::<Vec<_>>());
}

#[test]
fn a_line_too_long_to_read_is_skipped() {
    let huge = format!("{{\"blob\":\"{}\"}}", "x".repeat(LEAST * 5));
    let file = Temp::new("huge", &format!("{{\"a\":1}}\n{huge}\n{{\"b\":2}}\n"));
    let mut tail = Tail::from_start(&file.0);
    let batch = drain(&mut tail, LEAST);
    assert_eq!((texts(&batch.lines), batch.skipped), (vec!["{\"a\":1}", "{\"b\":2}"], 1));
    // With room for it, it is a line like any other.
    assert_eq!(drain(&mut Tail::from_start(&file.0), 1 << 20).lines.len(), 3);
}

#[test]
fn a_file_that_was_cut_is_read_again_from_its_start() {
    let file = Temp::new("cut", "{\"a\":1}\n{\"b\":2}\n");
    let mut tail = Tail::from_start(&file.0);
    assert_eq!(tail.poll(1 << 20).unwrap().lines.len(), 2);
    fs::write(&file.0, "{\"z\":0}\n").unwrap();
    let batch = tail.poll(1 << 20).unwrap();
    assert_eq!((texts(&batch.lines), batch.restarted), (vec!["{\"z\":0}"], true));
    assert!(!tail.poll(1 << 20).unwrap().restarted);
}

#[cfg(unix)]
#[test]
fn another_file_at_the_same_path_is_read_from_its_start() {
    let file = Temp::new("moved", "{\"a\":1}\n");
    let mut tail = Tail::from_start(&file.0);
    assert_eq!(tail.poll(1 << 20).unwrap().lines.len(), 1);
    // Set aside, and a longer one written in its place.
    let aside = Temp(file.0.with_extension("aside"));
    fs::rename(&file.0, &aside.0).unwrap();
    fs::write(&file.0, "{\"n\":1}\n{\"n\":2}\n{\"n\":3}\n").unwrap();
    let batch = tail.poll(1 << 20).unwrap();
    assert_eq!((batch.lines.len(), batch.restarted), (3, true));
}

#[test]
fn a_file_that_is_not_there_yet_is_waited_for() {
    let file = Temp::new("late", "");
    fs::remove_file(&file.0).unwrap();
    let mut tail = Tail::from_start(&file.0);
    assert!(tail.poll(1 << 20).is_err());
    assert!(Tail::from_end(&file.0).is_err());
    fs::write(&file.0, "{\"a\":1}\n").unwrap();
    assert_eq!(tail.poll(1 << 20).unwrap().lines.len(), 1);
}

#[test]
fn from_the_end_only_what_is_new_is_given() {
    let file = Temp::new("end", "{\"a\":1}\n{\"b\":2}\n{\"c\"");
    let mut tail = Tail::from_end(&file.0).unwrap();
    assert_eq!(tail.offset(), 16, "the line that is being written is still to come");
    assert!(tail.poll(1 << 20).unwrap().lines.is_empty());
    file.append(":3}\n{\"d\":4}\n");
    assert_eq!(texts(&tail.poll(1 << 20).unwrap().lines), ["{\"c\":3}", "{\"d\":4}"]);
    // What was there before is read backwards.
    let mut back = tail.backward();
    assert_eq!(texts(&back.page(1 << 20).unwrap()), ["{\"a\":1}", "{\"b\":2}"]);
    assert!(back.done() && back.page(1 << 20).unwrap().is_empty());
    let empty = Temp::new("empty", "");
    assert_eq!(Tail::from_end(&empty.0).unwrap().offset(), 0);
}

#[test]
fn pages_towards_the_beginning_have_every_line_once() {
    let lines: Vec<String> = (0..1_500).map(|i| format!("{{\"line\":{i},\"pad\":\"{}\"}}", "p".repeat(i % 97))).collect();
    let huge = format!("{{\"blob\":\"{}\"}}", "x".repeat(LEAST * 3 + 17));
    let mut all = lines.clone();
    all.insert(700, huge.clone());
    all.insert(0, huge.clone());
    let file = Temp::new("pages", &(all.join("\n") + "\n"));
    let mut back = Tail::from_end(&file.0).unwrap().backward();
    let mut pages: Vec<Vec<Line>> = Vec::new();
    let mut calls = 0;
    while !back.done() {
        let page = back.page(LEAST).unwrap();
        assert!(page.iter().map(|line| line.text.len()).sum::<usize>() <= LEAST);
        pages.push(page);
        calls += 1;
        assert!(calls < 10_000, "it ends");
    }
    let read: Vec<Line> = pages.into_iter().rev().flatten().collect();
    assert_eq!(texts(&read), lines.iter().map(String::as_str).collect::<Vec<_>>(), "all but the lines longer than a page");
    for line in read.iter().step_by(137) {
        assert_eq!(read_at(&file.0, line.place()).unwrap(), line.text);
    }
    // A page with room for them has them too.
    let mut back = Backward::new(&file.0, fs::metadata(&file.0).unwrap().len());
    assert_eq!(back.page(1 << 24).unwrap().len(), all.len());
}

#[test]
fn a_line_is_read_again_by_its_place() {
    let file = Temp::new("again", "{\"a\":1}\nhéllo\n");
    assert_eq!(read_at(&file.0, DetailRef { offset: 8, len: 6 }).unwrap(), "héllo");
    assert!(read_at(&file.0, DetailRef { offset: 8, len: 600 }).is_err(), "past the end");
    assert!(read_at(&file.0, DetailRef { offset: 0, len: limits::DETAIL_LINE + 1 }).is_err());
}

#[test]
fn a_pipe_is_no_transcript_and_holds_up_nobody() {
    let file = Temp::new("pipe", "");
    fs::remove_file(&file.0).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&file.0).status().unwrap().success());
    let (done, hears) = std::sync::mpsc::channel();
    let path = file.0.clone();
    std::thread::spawn(move || {
        let place = DetailRef { offset: 0, len: 1 };
        let _ = done.send([Tail::from_start(&path).poll(1).is_err(), Tail::from_end(&path).is_err(), read_at(&path, place).is_err()]);
    });
    assert_eq!(hears.recv_timeout(std::time::Duration::from_secs(5)), Ok([true; 3]));
}

/// It was cut once more between two looks at it: its length is not what it was.
#[test]
fn that_it_starts_again_is_said_also_when_reading_failed_first() {
    let file = Temp::new("again", "{\"a\":1}\n{\"b\":2}\n");
    let mut tail = Tail::from_start(&file.0);
    tail.poll(1 << 20).unwrap();
    let new = "{\"c\":3}\n";
    let id = tail.file.map(|(dev, ino)| (dev, ino + 1));
    assert!(tail.read(io::Cursor::new(""), new.len() as u64, id, 1 << 20).is_err());
    let batch = tail.read(io::Cursor::new(new), new.len() as u64, id, 1 << 20).unwrap();
    assert_eq!((batch.restarted, texts(&batch.lines)), (true, vec!["{\"c\":3}"]));
    assert!(!tail.read(io::Cursor::new(new), new.len() as u64, id, 1 << 20).unwrap().restarted, "once");
}
