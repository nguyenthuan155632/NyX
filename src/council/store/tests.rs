use std::os::unix::fs::PermissionsExt;

use nyx_council::{Act, Actor, AgentKind, Do, Mode, Start};

use super::super::disk::Real;
use super::super::log::tests::acts;
use super::*;

/// A folder that goes with the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("nyx-council-{}-{n}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Folder(path)
    }

    pub fn store(&self) -> Store {
        Store::new(self.0.clone(), Box::new(Real))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A Council of `n` acts that was written, and closed again.
fn written(name: &str, n: usize) -> (Folder, CouncilId, Vec<Vec<Event>>) {
    let folder = Folder::new(name);
    let acts = acts(n);
    let council = Council::of(&acts.concat().into_iter().collect());
    let mut store = folder.store();
    store.begin(&council.id).unwrap();
    for act in &acts {
        store.save_events(&council.id, &[act]).unwrap();
    }
    (folder, council.id.clone(), acts)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn what_was_saved_is_there_again_and_nobody_else_can_read_it() {
    let (folder, id, acts) = written("again", 3);
    let own = folder.0.join(id.as_str());
    let opened = folder.store().open(&id).unwrap();
    assert_eq!(opened.read_only, None);
    assert_eq!(*opened.council, *Council::of(&acts.concat().into_iter().collect()));
    assert!(opened.council.log().is_whole());
    for path in [&folder.0, &own, &own.join("sealed"), &own.join("things")] {
        assert_eq!(mode(path), 0o700, "{path:?}");
    }
    for path in ["log.jsonl", "lock"] {
        assert_eq!(mode(&own.join(path)), 0o600, "{path}");
    }
}

#[test]
fn a_last_act_that_is_cut_goes_and_the_next_one_follows() {
    let (folder, id, acts) = written("cut", 3);
    let path = folder.0.join(id.as_str()).join("log.jsonl");
    let whole = fs::read(&path).unwrap();
    fs::write(&path, &whole[..whole.len() - 9]).unwrap();
    let mut store = folder.store();
    let opened = store.open(&id).unwrap();
    assert_eq!((opened.read_only, opened.council.seq as usize), (None, acts[..2].concat().len()));
    assert_eq!(log::read(&fs::read(&path).unwrap()).end, End::Whole, "it was cut off");
    store.save_events(&id, &[&acts[2]]).unwrap();
    assert_eq!(fs::read(&path).unwrap(), whole);
}

#[test]
fn damage_in_the_middle_makes_it_read_only_and_keeps_a_copy() {
    let (folder, id, acts) = written("damaged", 4);
    let own = folder.0.join(id.as_str());
    let mut bytes = fs::read(own.join("log.jsonl")).unwrap();
    let second = log::lines(&acts[0]).len() + 30;
    bytes[second] ^= 1;
    fs::write(own.join("log.jsonl"), &bytes).unwrap();
    let mut store = folder.store();
    let opened = store.open(&id).unwrap();
    assert!(opened.read_only.unwrap().contains("log.damaged"));
    assert_eq!(opened.council.seq as usize, acts[0].len());
    assert_eq!(fs::read(own.join("log.damaged")).unwrap(), bytes);
    assert_eq!(fs::read(own.join("log.jsonl")).unwrap(), bytes, "the log itself is not touched");
    assert!(store.save_events(&id, &[&acts[1]]).is_err());
}

#[test]
fn the_log_of_a_newer_nyx_can_only_be_read() {
    let (folder, id, acts) = written("newer", 2);
    let path = folder.0.join(id.as_str()).join("log.jsonl");
    let mut bytes = fs::read(&path).unwrap();
    let json = r#"{"v":2,"seq":9,"what":1}"#;
    bytes.extend(format!("{:08x} {json}\n\n", crc32(json.as_bytes())).bytes());
    fs::write(&path, &bytes).unwrap();
    let opened = folder.store().open(&id).unwrap();
    assert!(opened.read_only.unwrap().contains("newer NyX"));
    assert_eq!(opened.council.seq as usize, acts.concat().len());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_state_spares_the_events_before_it_and_is_thrown_away_when_it_does_not_fit() {
    let (folder, id, acts) = written("state", 4);
    let path = folder.0.join(id.as_str()).join("state.json");
    let half = Council::of(&acts[..2].concat().into_iter().collect());
    let all = Council::of(&acts.concat().into_iter().collect());
    let sum = log::sum(acts[1].last().unwrap());
    // Older than the log: what came after it is applied, and what was before is known.
    folder.store().save_state(&half, sum).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let sums = log::read(&fs::read(path.with_file_name("log.jsonl")).unwrap()).sums;
    assert_eq!(restore(&text, &sums).unwrap().0, half.seq as usize);
    let opened = folder.store().open(&id).unwrap().council;
    assert_eq!(*opened, *all);
    assert!(opened.log().is_whole());
    // Of another event, damaged, of more events than there are, or nonsense.
    folder.store().save_state(&half, sum ^ 1).unwrap();
    let wrong = fs::read_to_string(&path).unwrap();
    let damaged = text.replacen("Objective 1", "Objective 7", 1);
    assert_ne!(damaged, text);
    for bad in [&wrong, &damaged, "", "{}\n{}", &text[..text.len() / 2]] {
        assert!(restore(bad, &sums).is_none());
        fs::write(&path, bad).unwrap();
        assert_eq!(*folder.store().open(&id).unwrap().council, *all);
    }
    assert!(restore(&text, &sums[..1]).is_none());
}

#[test]
fn another_nyx_has_it_until_that_ends() {
    let (folder, id, _) = written("lock", 1);
    let path = folder.0.join(id.as_str()).join("lock");
    let mut first = folder.store();
    assert_eq!(first.open(&id).unwrap().read_only, None);
    let mut second = folder.store();
    let opened = second.open(&id).unwrap();
    assert!(opened.read_only.unwrap().contains(&format!("process {}", std::process::id())));
    drop(first);
    // What is in the file says nothing once nobody holds it.
    fs::write(&path, "999999\n").unwrap();
    assert_eq!(second.open(&id).unwrap().read_only, None);
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{}\n", std::process::id()));
}

#[test]
fn the_index_is_made_anew_when_it_is_damaged() {
    let (folder, id, acts) = written("index", 2);
    let store = folder.store();
    let all = Council::of(&acts.concat().into_iter().collect());
    let entry = entry(&all, "/work".into()).unwrap();
    assert_eq!((entry.title.as_str(), entry.state), ("Objective 1", EntryState::Open));
    store.save_index(std::slice::from_ref(&entry)).unwrap();
    assert_eq!(store.index(), [entry.clone()]);
    fs::write(folder.0.join("index.json"), "[{").unwrap();
    let found = [Entry { folder: String::new(), ..entry }];
    assert_eq!(store.index(), found);
    // It ended before the list was written: what is in the folder is not forgotten.
    fs::write(folder.0.join("index.json"), "[]").unwrap();
    assert_eq!(store.index(), found);
    fs::write(folder.0.join("index.json"), r#"[{"id":"../../etc","title":"x","state":"open"}]"#).unwrap();
    assert_eq!(store.index(), found);
    assert!(folder.store().open(&"../x".into()).is_err());
    assert!(id.as_str().starts_with("cn_"));
}

fn sealed(envelope: bool) -> (Folder, CouncilId, Answer) {
    let folder = Folder::new(if envelope { "sealed" } else { "missing" });
    let mut next = 1u64;
    let mut ids = || {
        next += 7;
        next
    };
    let mut council = Council::new();
    let mut store = folder.store();
    let answer: Answer = serde_json::from_value(serde_json::json!({ "proposal": { "summary": "Secret words", "claims": [{ "kind": "solution", "text": "t", "why": "w" }] } })).unwrap();
    let mut acts = vec![(Actor::window(), Do::Create(Start::new("x", Mode::Debate, &[AgentKind::Claude, AgentKind::Codex])))];
    let mut i = 0;
    while let Some((who, what)) = acts.pop() {
        let act = Act::new(what);
        let events = council.decide(who, act, 1000, &mut ids).unwrap();
        events.iter().for_each(|event| council.apply(event));
        if i == 0 {
            store.begin(&council.id).unwrap();
        }
        if i == 3 {
            council.hold(answer.clone());
            store.save_bodies(&council.id, &[Kept::Sealed(answer.hash(), answer.clone())]).unwrap();
        }
        store.save_events(&council.id, &[&events]).unwrap();
        i += 1;
        let join = |seat: nyx_council::SeatId, agent, session: &str| {
            let code = council.main().seat(seat).unwrap().invitation.clone().unwrap().code;
            let occupant = nyx_council::Occupant { agent, session: session.into(), model: None, folder: String::new(), knew: Default::default(), elsewhere: false, since: 0 };
            (Actor::seat(seat), Do::Join { code, occupant })
        };
        match i {
            1 => acts.push(join(nyx_council::SeatId::A, AgentKind::Claude, "s1")),
            2 => acts.push(join(nyx_council::SeatId::B, AgentKind::Codex, "s2")),
            3 => {
                let envelope = council.main().envelopes.first().unwrap().id.clone();
                acts.push((Actor::seat(nyx_council::SeatId::A), Do::Seal { envelope, answer: Some(answer.clone()) }));
            }
            _ => {}
        }
    }
    (folder, council.id.clone(), answer)
}

#[test]
fn what_is_sealed_is_in_a_file_of_its_own_and_comes_back() {
    let (folder, id, answer) = sealed(true);
    let own = folder.0.join(id.as_str());
    assert!(!fs::read_to_string(own.join("log.jsonl")).unwrap().contains("Secret words"));
    let file = own.join("sealed").join(format!("{}.json", answer.hash()));
    assert_eq!(mode(&file), 0o600);
    let opened = folder.store().open(&id).unwrap();
    assert!(opened.missing.is_empty());
    // It is known again: without its words the person could not open the envelope.
    let mut council = opened.council;
    let envelope = council.main().envelopes[0].id.clone();
    let events = council.decide(Actor::window(), Act::new(Do::Reveal { envelope, hold_back: BTreeMap::new() }), 2000, &mut || 5u64).unwrap();
    events.iter().for_each(|event| council.apply(event));
    assert!(log::lines(&events).contains("Secret words"));
}

#[test]
fn a_body_that_is_gone_or_is_another_one_is_named_as_missing() {
    let (folder, id, answer) = sealed(false);
    let file = folder.0.join(id.as_str()).join("sealed").join(format!("{}.json", answer.hash()));
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("Secret", "Other")).unwrap();
    assert_eq!(folder.store().open(&id).unwrap().missing, [answer.hash()]);
    fs::remove_file(&file).unwrap();
    assert_eq!(folder.store().open(&id).unwrap().missing, [answer.hash()]);
}

#[test]
fn a_file_that_no_event_names_goes_after_a_day() {
    let (folder, id, _) = written("unnamed", 1);
    let things = folder.0.join(id.as_str()).join("things");
    for (name, hours) in [("old", 25), ("new", 23), (".half.tmp", 25)] {
        let file = File::create(things.join(name)).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
    }
    folder.store().open(&id).unwrap();
    let left: Vec<_> = fs::read_dir(&things).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(left, ["new"]);
}
