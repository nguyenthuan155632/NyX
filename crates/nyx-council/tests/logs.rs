//! Logs that were written once and have to be read for ever. `logs/` has some
//! of each version of the format, and beside each the state that it gives. They
//! are never changed: who changes an event or the fold sees here what becomes
//! of the Councils that people have.
//!
//! For a new one put `vN-name.log` there and run this with `COUNCIL_NEW_LOGS=1`:
//! the state is written beside it, if there is none yet.

use std::collections::BTreeSet;
use std::path::PathBuf;

use nyx_council::*;
use serde_json::{Value, json};

fn logs() -> Vec<(String, String, PathBuf)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/logs");
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    let mut all: Vec<_> = files
        .filter(|f| f.extension().is_some_and(|e| e == "log"))
        .map(|f| {
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&f).unwrap(), f.with_extension("json"))
        })
        .collect();
    all.sort();
    assert!(all.len() > 20);
    all
}

fn read(name: &str, text: &str) -> Log {
    let (log, ended) = Log::read(text.lines());
    assert_eq!(ended, None, "{name}");
    log
}

/// If all that was known is there still. What is new beside it may be.
fn has(now: &Value, then: &Value, at: &str) {
    match (now, then) {
        (Value::Object(now), Value::Object(then)) => {
            for (key, value) in then {
                let Some(now) = now.get(key) else { panic!("{at}.{key} is gone") };
                has(now, value, &format!("{at}.{key}"));
            }
        }
        (Value::Array(now), Value::Array(then)) => {
            assert_eq!(now.len(), then.len(), "{at}");
            now.iter()
                .zip(then)
                .enumerate()
                .for_each(|(i, (n, t))| has(n, t, &format!("{at}[{i}]")));
        }
        _ => assert_eq!(now, then, "{at}"),
    }
}

#[test]
fn old_logs_give_the_state_beside_them() {
    for (name, text, beside) in logs() {
        let council = Council::of(&read(&name, &text));
        let state = council.snapshot();
        if !beside.exists() && std::env::var_os("COUNCIL_NEW_LOGS").is_some() {
            std::fs::write(&beside, format!("{state}\n")).unwrap();
        }
        let then = std::fs::read_to_string(&beside).expect("run it with COUNCIL_NEW_LOGS=1");
        has(&serde_json::from_str(&state).unwrap(), &serde_json::from_str(&then).unwrap(), &name);
        let again = Council::restore(&then).unwrap();
        assert_eq!(again.snapshot(), state, "{name}, from its state of then");
        assert_eq!(council.broken, None);
    }
}

#[test]
fn a_log_read_twice_is_the_same_as_once() {
    for (name, text, _) in logs() {
        let log = read(&name, &text);
        let once = Council::of(&log);
        let mut twice = Council::new();
        for event in log.events() {
            twice.apply(event);
            twice.apply(event);
        }
        log.events().for_each(|e| twice.apply(e));
        assert!(*twice == *once, "{name}");
        assert_eq!(twice.log().events().count(), once.log().events().count());
    }
}

/// Each kind of event is in one of the logs, and is the same after it was
/// written and read.
#[test]
fn every_kind_of_event_is_one_line_and_back() {
    let mut kinds: BTreeSet<&str> = Body::KINDS.iter().copied().collect();
    for (name, text, _) in logs() {
        for (event, line) in read(&name, &text).events().zip(text.lines()) {
            kinds.remove(event.body.kind());
            let written = log::line(event);
            assert!(!written.contains('\n'));
            assert_eq!(log::read(&written).unwrap(), *event);
            let of = |line: &str| serde_json::from_str::<Value>(&line[9..]).unwrap();
            has(&of(&written), &of(line), &name);
            for key in ["v", "seq", "at", "by", "op", event.body.kind()] {
                assert!(of(line).get(key).is_some(), "{key} in {line}");
            }
        }
    }
    assert!(kinds.is_empty(), "no log has {kinds:?}");
}

fn first() -> (Log, Value) {
    let (name, text, _) = logs().remove(0);
    let json = serde_json::from_str(&text.lines().next().unwrap()[9..]).unwrap();
    (read(&name, &text), json)
}

#[test]
fn a_field_that_came_later_is_left_out() {
    let (log, mut json) = first();
    json["shade"] = json!("blue");
    json["created"]["weather"] = json!({ "sun": true });
    assert_eq!(log::read_json(&json.to_string()).unwrap(), *log.events().next().unwrap());
}

/// Nothing is guessed: it is read up to there, and told apart from damage.
#[test]
fn what_a_newer_one_wrote_ends_the_log() {
    let (_, text, _) = logs().remove(0);
    let lines: Vec<&str> = text.lines().collect();
    let with = |change: &dyn Fn(&mut Value)| {
        let mut json: Value = serde_json::from_str(&lines[3][9..]).unwrap();
        change(&mut json);
        let json = json.to_string();
        let line = format!("{:08x} {json}", log::crc32(json.as_bytes()));
        let all =
            lines[..3].iter().copied().chain([line.as_str()]).chain(lines[4..].iter().copied());
        let (log, ended) = Log::read(all);
        assert_eq!(log.last(), 3);
        ended.unwrap()
    };
    let version = with(&|json| json["v"] = json!(VERSION + 1));
    assert_eq!(version, Unread::Newer(format!("version {}", VERSION + 1)));
    let kind = with(&|json| {
        let map = json.as_object_mut().unwrap();
        map.retain(|k, _| !Body::KINDS.contains(&k.as_str()));
        map.insert("teleported".into(), json!({}));
    });
    assert!(matches!(&kind, Unread::Newer(w) if w.contains("teleported")), "{kind}");
    let value = with(&|json| json["joined"]["sure"] = json!("by_scent"));
    assert!(matches!(value, Unread::Newer(_)), "{value}");
}

#[test]
fn a_damaged_line_ends_the_log() {
    let (name, text, _) = logs().remove(0);
    let whole = read(&name, &text).last();
    let (log, ended) = Log::read(text[..text.len() - 20].lines());
    assert_eq!(log.last(), whole - 1);
    assert!(matches!(ended, Some(Unread::Broken(_))));
    let changed = text.replacen("\"seq\":3,", "\"seq\":4,", 1);
    let (log, ended) = Log::read(changed.lines());
    assert_eq!((log.last(), matches!(ended, Some(Unread::Broken(_)))), (2, true));
    let gap = text.lines().take(4).chain(text.lines().skip(5));
    let (log, ended) = Log::read(gap);
    assert_eq!((log.last(), matches!(ended, Some(Unread::Broken(_)))), (4, true));
}

/// Replay goes on from a state that is near, and comes to the same.
#[test]
fn a_moment_from_near_is_the_same_as_from_the_start() {
    for (name, text, _) in logs() {
        let log = read(&name, &text);
        let half = log.last() / 2;
        let mut near = Council::new();
        log.events().take_while(|e| e.seq <= half).for_each(|e| near.apply(e));
        for branch in Council::of(&log).branches.iter().map(|b| b.id.clone()) {
            for seq in [1, half - 1, half, half + 1, log.last() - 1, log.last()] {
                let whole = Council::at(&log, branch.clone(), seq);
                let short = Past::near(&near, &log, branch.clone(), seq);
                assert!(whole.state() == short.state(), "{name} {branch} {seq}");
                assert!(whole.head() == short.head(), "{name} {branch} {seq}");
            }
        }
    }
}
