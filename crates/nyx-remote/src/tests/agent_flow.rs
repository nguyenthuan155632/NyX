//! Conversations that change in any way and at any time: what a phone has
//! always comes to be what the Mac has.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::mac::{LONG, refused};
use super::raw::Raw;
use super::talk::{Office, Said, message, permission};
use crate::agent_news::{Window, news};
use crate::latest::{Latest, Snapshot};
use crate::limits::MAX_AGENT_ITEMS;
use crate::wire::FromMac;
use crate::{AgentChange, AgentInfo, AgentStatus, AgentView, Event};

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    /// Something that may happen to `said`. `fresh` is the next id that is new.
    fn change(&mut self, said: &Said, fresh: &mut u64) -> AgentChange {
        let mut change = AgentChange { reset: self.below(40) == 0, ..AgentChange::default() };
        if self.below(3) == 0 {
            change.status = Some([AgentStatus::Waiting, AgentStatus::Finished, AgentStatus::Working { activity: None }][self.below(3) as usize].clone());
        }
        if self.below(3) == 0 {
            let id = self.below(3).to_string();
            change.ask = Some((self.below(2) == 0).then(|| permission(&id)));
        }
        if self.below(3) == 0 {
            change.info = Some((self.below(4) > 0).then(|| AgentInfo { context_pct: Some(self.below(100) as u8), ..AgentInfo::default() }));
        }
        change.agents_running = (self.below(3) == 0).then(|| self.below(3) as u32);
        for _ in 0..self.below(6) {
            // Also one from long ago, which has made room already.
            let old = (!said.items.is_empty() && !change.reset && self.below(2) == 0).then(|| said.items[self.below(said.items.len() as u64) as usize].id().to_owned());
            let id = old.unwrap_or_else(|| {
                *fresh += 1;
                fresh.to_string()
            });
            change.upserts.push(message(id, &format!("text {}", self.below(5))));
        }
        change
    }
}

/// Without a connection: any number of moments between two that are sent.
#[test]
fn what_a_phone_puts_together_is_what_the_mac_has() {
    for seed in 1..=60 {
        let (mut dice, mut fresh, mut said) = (Dice(seed), 0, Said::default());
        let mut window = Window::new(AgentView::default());
        let mut sent = window.moment(0, 0);
        let (mut phone, mut conversation) = (sent.view(), 0);
        for step in 1..400 {
            let change = dice.change(&said, &mut fresh);
            conversation += u64::from(change.reset);
            said.apply(change.clone());
            window.apply(change);
            if dice.below(4) == 0 {
                let now = window.moment(step, conversation);
                assert_eq!(now.view(), said.view());
                // As it is written.
                let text = serde_json::to_string(&news(&sent, &now)).unwrap();
                serde_json::from_str::<crate::agent_news::AgentNews>(&text).unwrap().apply(&mut phone);
                assert_eq!(phone, said.view(), "seed {seed}, step {step}: {text}");
                sent = now;
            }
        }
        assert!(fresh as usize > MAX_AGENT_ITEMS);
    }
}

#[test]
fn only_what_changed_is_on_its_way() {
    let mut window = Window::new(AgentView { items: (0..200).map(|id| message(id, "x")).collect(), ..AgentView::default() });
    let old = window.moment(1, 0);
    window.apply(AgentChange { upserts: vec![message(200, "new"), message(5, "other")], ..AgentChange::default() });
    let news = news(&old, &window.moment(2, 0));
    assert_eq!((news.drop, news.items, news.reset, news.status, news.ask), (1, vec![message(5, "other"), message(200, "new")], false, None, None));
}

/// The same over a connection, while the phone reads as it comes.
#[test]
fn a_phone_always_comes_to_have_what_the_mac_has() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let (mut dice, mut fresh) = (Dice(99), 0);
    session.agent_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    let mut last = AgentView::default();
    for round in 0..60 {
        for _ in 0..dice.below(12) {
            let said = mac.talk.panes.lock().unwrap()[&7].clone();
            mac.happen(7, dice.change(&said, &mut fresh));
        }
        if round % 10 == 9 {
            session.agent_open(7, LONG).unwrap();
            last = AgentView { status: AgentStatus::Unavailable, ..last };
        }
        if mac.view(7) != last {
            mac.follow(&session, 7);
            last = mac.view(7);
        }
    }
}

/// One that takes nothing from the network for a while, and one beside it.
#[test]
fn a_phone_that_falls_behind_goes_on_with_the_newest() {
    let mac = Office::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    let first = stuck.ask(r#"{"t":"agent_open","id":2,"pane":7}"#).result.unwrap();
    let mut has: AgentView = serde_json::from_value(first).unwrap();
    let session = mac.session(&mac.pair("Phone"));
    session.agent_open(7, LONG).unwrap();
    // More than the system keeps for a connection that nobody reads.
    const CHANGES: usize = 600;
    for id in 0..CHANGES {
        mac.say(7, message(id, &format!("{id}{}", "x".repeat(30_000))));
        if id % 50 == 0 {
            session.next_event(LONG).unwrap();
        }
    }
    mac.say(7, message(CHANGES - 1, "the end"));
    // The oldest made room, as together they are too long.
    let whole = session.agent_open(7, LONG).unwrap();
    assert!(whole.items.len() < 60 && whole.items.last() == Some(&message(CHANGES - 1, "the end")));
    let mut taken = 0;
    while has != whole {
        let FromMac::Agent { pane: 7, news } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
        news.apply(&mut has);
        taken += 1;
    }
    assert!(taken < CHANGES / 2, "{taken} pushes");
    mac.say(7, message("on", "x"));
    let FromMac::Agent { news, .. } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
    assert_eq!((news.reset, news.items), (false, vec![message("on", "x")]));
}

/// The app says what changed while the conversation is read, before the phone
/// has it.
#[test]
fn nothing_is_lost_while_a_conversation_is_opened() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    let server = mac.server.shared.clone();
    let talk = mac.talk.clone();
    let mut id = 0;
    let mut meanwhile = move |count: usize| {
        for _ in 0..count {
            id += 1;
            let change = AgentChange { upserts: vec![message(id, "meanwhile")], ..AgentChange::default() };
            talk.panes.lock().unwrap().get_mut(&7).unwrap().apply(change.clone());
            server.agents.changed(&7.into(), change);
        }
    };
    meanwhile(1);
    let mut rounds = 0;
    *mac.talk.meanwhile.lock().unwrap() = Some(Box::new(move || {
        rounds += 1;
        // The third time there is more than is kept of it.
        meanwhile(if rounds == 3 { 300 } else { 3 });
    }));
    for reads in [1, 2, 4] {
        assert_eq!(session.agent_open(7, LONG).unwrap(), mac.view(7));
        mac.follow(&session, 7);
        assert_eq!(mac.talk.read.load(Ordering::SeqCst), reads);
    }
    let (server, mut id) = (mac.server.shared.clone(), 0);
    *mac.talk.meanwhile.lock().unwrap() = Some(Box::new(move || {
        for _ in 0..300 {
            id += 1;
            server.agents.changed(&8.into(), AgentChange { upserts: vec![message(id, "x")], ..AgentChange::default() });
        }
    }));
    assert!(refused(session.agent_open(8, LONG)).contains("faster"));
}

/// Opening and closing while the agent goes on.
#[test]
fn a_conversation_can_be_opened_and_closed_while_it_changes() {
    let mac = Office::new();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..40 {
                session.agent_open(7, LONG).unwrap();
                assert!(matches!(session.next_event(LONG), Some(Event::Agent { pane: 7, .. })));
                session.agent_close(7, LONG).unwrap();
                assert_eq!(session.next_event(Duration::ZERO), None);
            }
            session.agent_open(7, LONG).unwrap();
        });
        for id in 0..400 {
            mac.say(7, message(id, "x"));
            std::thread::sleep(Duration::from_micros(300));
        }
    });
    // It may have come to an end before that.
    mac.say(7, message("last", "x"));
    mac.follow(&session, 7);
}

struct Number(u64, &'static str);

impl Snapshot for Number {
    fn revision(&self) -> u64 {
        self.0
    }

    fn looks_like(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

#[test]
fn what_was_found_out_earlier_never_comes_after_what_is_newer() {
    let mut latest = Latest::default();
    let show = |latest: &mut Latest<u8, Number>, revision, text| latest.show(&1, &Number(revision, text).into());
    show(&mut latest, 1, "nobody watches");
    assert!(latest.next().is_none());
    latest.begin(1, Number(5, "a").into());
    show(&mut latest, 4, "old");
    assert!(latest.next().is_none());
    show(&mut latest, 7, "a");
    show(&mut latest, 6, "b");
    assert!(latest.next().is_none(), "it had the newest all the time");
    show(&mut latest, 8, "c");
    show(&mut latest, 9, "d");
    let due = latest.next().unwrap();
    assert_eq!((due.key, due.from.unwrap().1, due.to.1), (1, "a", "d"));
    show(&mut latest, 10, "e");
    latest.close(&1);
    assert!(latest.next().is_none());
}
