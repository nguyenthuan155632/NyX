//! A draft on its way to an agent, with nothing that runs: what `send` is
//! given stands for the bytes. `app::pilot::delivery` has real programs.

use nyx_vt::{Config, Point, Terminal};
use winit::event::Ime;

use super::super::{AgentKind, Picked, Source, terminal};
use super::*;
use crate::gitpanel::findings::Repairs;
use crate::pilot::Request;
use crate::pilot::destination::Job;
use crate::popup::{Does, Row};

const PANE: u64 = 7;

fn dest(pane: u64) -> Dest {
    Dest { agent: Agent { pane, job: Job::stand_in(AgentKind::Claude, pane as i32) }, label: format!("Claude · {pane}") }
}

/// Pilot with "why?" in it and two lines of a terminal, and the agents that
/// run.
struct Draft {
    pilot: Pilot,
    term: Terminal,
    now: Instant,
    sent: Vec<(u64, String)>,
}

impl Draft {
    fn new(live: &[Dest]) -> Self {
        let mut term = Terminal::new(60, 8, Config::default());
        term.advance(b"first error\r\nsecond error\r\nthird error\r\n");
        let (mut pilot, now) = (Pilot::new(), Instant::now());
        pilot.edit(Edit::Insert("why?".into()));
        for line in 0..2 {
            pilot.pick(PANE, &mut term, Point::new(line, 0));
        }
        pilot.agents_are(live.to_vec(), now);
        Self { pilot, term, now, sent: Vec::new() }
    }

    /// Return, so long after what was before it.
    fn enter(&mut self, after: Duration) -> Next {
        self.enter_with(after, true, Ok(()))
    }

    fn enter_with(&mut self, after: Duration, shown: bool, does: Result<(), Refused>) -> Next {
        self.now += after;
        let sent = &mut self.sent;
        self.pilot.next(self.now, shown, |to, text| {
            does?;
            sent.push((to.agent.pane, text.text().into()));
            Ok(())
        })
    }
}

/// The references in `text`, as they are read there.
fn refs(text: &str) -> Vec<&str> {
    text.split_whitespace().filter(|word| word.starts_with("p_")).collect()
}

const SOON: Duration = Duration::from_millis(80);
const LATER: Duration = Duration::from_secs(2);

#[test]
fn it_is_shown_first_and_then_goes_exactly_as_shown() {
    let mut d = Draft::new(&[dest(1)]);
    assert_eq!(d.enter(LATER), Next::Review);
    assert!(d.sent.is_empty() && d.pilot.covers());
    let review = d.pilot.reviewed().unwrap();
    let shown = review.text().text().to_string();
    assert_eq!(review.to().label, "Claude · 1");
    let [a, b] = refs(&shown)[..] else { panic!("{shown}") };
    let back = |letter, reference| format!("To highlight {letter} while explaining, run nyx pilot point {reference} \"short label\"");
    let part = |letter, text, reference| format!("Target {letter} · terminal · {text}\n> {text}\n{}", back(letter, reference));
    assert_eq!(shown, format!("why?\n\n{}\n\n{}", part("A", "first error", a), part("B", "second error", b)));
    assert_eq!(d.enter(LATER), Next::Given);
    assert_eq!(d.sent, [(1, shown)]);
}

#[test]
fn presses_that_come_twice_insert_once() {
    let mut d = Draft::new(&[dest(1)]);
    // Both clicks of a double-click, on the button that shows it.
    assert_eq!((d.enter(LATER), d.enter(SOON)), (Next::Review, Next::Nothing));
    // And again, on the one that inserts it: three more for good measure.
    assert_eq!(d.enter(LATER), Next::Given);
    assert!(d.pilot.bounced(d.now + SOON) && !d.pilot.bounced(d.now + LATER));
    for after in [Duration::ZERO, SOON, LATER] {
        assert_eq!(d.enter(after), Next::Nothing);
    }
    assert_eq!(d.sent.len(), 1);
}

#[test]
fn what_is_not_on_screen_does_not_go() {
    let mut d = Draft::new(&[dest(1)]);
    d.enter(LATER);
    assert_eq!(d.enter_with(LATER, false, Ok(())), Next::Nothing);
    assert!(d.sent.is_empty() && d.pilot.reviewed().is_some());
}

#[test]
fn whatever_changes_the_draft_has_it_shown_again() {
    let changes: [fn(&mut Draft); 6] = [
        |d| d.pilot.edit(Edit::Insert(" now".into())),
        |d| drop(d.pilot.remove(Slot::B)),
        |d| assert!(matches!(d.pilot.pick(PANE, &mut d.term, Point::new(2, 0)), Picked::Asks(None))),
        |d| assert!(terminal::turn_around(&mut d.term, d.pilot.target_mut(Slot::A).unwrap())),
        |d| assert!(d.pilot.ime(&Ime::Preedit("ế".into(), None))),
        |d| d.pilot.choose(dest(2).agent),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut d = Draft::new(&[dest(1), dest(2)]);
        d.pilot.choose(dest(1).agent);
        assert_eq!(d.enter(LATER), Next::Review);
        change(&mut d);
        assert!(d.pilot.reviewed().is_none(), "{i}");
        d.enter(LATER);
        assert!(d.sent.is_empty(), "{i}: it was not shown as it is now");
    }
}

#[test]
fn between_several_agents_the_person_chooses() {
    let mut d = Draft::new(&[dest(1), dest(2)]);
    for _ in 0..3 {
        assert_eq!(d.enter(LATER), Next::Choose);
    }
    d.pilot.choose(dest(2).agent);
    assert_eq!(d.enter(LATER), Next::Review);
    // One that comes or goes meanwhile changes nothing.
    d.pilot.agents_are(vec![dest(1), dest(2), dest(3)], d.now);
    assert_eq!(d.enter(LATER), Next::Given);
    assert_eq!(d.sent[0].0, 2);
}

#[test]
fn the_menu_has_every_agent_and_ticks_the_one_it_is_for() {
    let rows = |d: &Draft| {
        let row = |r: &Row| match r {
            Row::Item(i) => (i.name.clone(), i.ticked, matches!(i.does, Does::Tell(_))),
            Row::Note(says) => (says.to_string(), None, false),
            _ => panic!("nothing else is in it"),
        };
        d.pilot.menu().entries.iter().map(row).collect::<Vec<_>>()
    };
    let mut d = Draft::new(&[dest(1), dest(2)]);
    assert_eq!(rows(&d), [("Claude · 1".into(), Some(false), true), ("Claude · 2".into(), Some(false), true)]);
    d.pilot.choose(dest(2).agent);
    assert_eq!(rows(&d).iter().map(|r| r.1).collect::<Vec<_>>(), [Some(false), Some(true)]);
    d.pilot.agents_are(Vec::new(), d.now);
    assert_eq!(rows(&d), [("No Claude Code or Codex runs in NyX".into(), None, false)]);
}

#[test]
fn the_agent_a_target_is_from_is_meant() {
    let mut d = Draft::new(&[dest(1), dest(PANE)]);
    assert_eq!(d.pilot.to(), To::One(&dest(PANE)));
    assert_eq!((d.enter(LATER), d.enter(LATER)), (Next::Review, Next::Given));
    assert_eq!(d.sent[0].0, PANE);
}

#[test]
fn one_that_was_shown_is_not_swapped_for_another() {
    let mut d = Draft::new(&[dest(1)]);
    assert_eq!(d.enter(LATER), Next::Review);
    d.pilot.agents_are(vec![dest(2)], d.now);
    assert_eq!(d.enter_with(LATER, true, Err(Refused::Ended)), Next::Refused(Refused::Ended));
    // Back at the draft, with one agent left, it still asks.
    d.pilot.uncover();
    assert_eq!(d.pilot.to(), To::Gone(&dest(1)));
    assert_eq!(d.enter(LATER), Next::Choose);
    // With none there is nothing to ask.
    d.pilot.agents_are(Vec::new(), d.now);
    assert_eq!(d.enter(LATER), Next::Nothing);
    assert!(d.sent.is_empty());
}

#[test]
fn what_is_refused_is_kept_and_can_go_later() {
    for why in [Refused::Closed, Refused::Ended, Refused::Replaced, Refused::Editor, Refused::Starting, Refused::Unmarked, Refused::Busy] {
        let mut d = Draft::new(&[dest(1)]);
        let text = d.pilot.payload();
        d.enter(LATER);
        assert_eq!(d.enter_with(LATER, true, Err(why)), Next::Refused(why));
        assert_eq!(d.pilot.reviewed().unwrap().refused(), Some(why));
        assert!(d.pilot.payload() == text && d.pilot.targets().count() == 2 && !why.says().is_empty());
        assert_eq!(d.enter(LATER), Next::Given);
        assert_eq!(d.sent.len(), 1);
    }
}

#[test]
fn nothing_goes_without_an_agent_or_anything_to_say() {
    let mut d = Draft::new(&[]);
    assert_eq!((d.enter(LATER), d.pilot.to()), (Next::Nothing, To::Nobody));
    let mut d = Draft::new(&[dest(1)]);
    // A pick waits for its slot first.
    d.pilot.pick(PANE, &mut d.term, Point::new(2, 0));
    assert_eq!(d.enter(LATER), Next::Nothing);
    let mut empty = Pilot::new();
    empty.edit(Edit::Insert("  ".into()));
    empty.agents_are(vec![dest(1)], d.now);
    assert_eq!(empty.next(d.now, true, |_, _| -> Result<(), Refused> { panic!("nothing to send") }), Next::Nothing);
}

#[test]
fn once_it_went_the_targets_stay_and_the_keys_and_clicks_do_not() {
    let mut d = Draft::new(&[dest(1)]);
    assert!(d.pilot.has_keys(false) && d.pilot.picks());
    assert_eq!((d.enter(LATER), d.enter(LATER)), (Next::Review, Next::Given));
    assert_eq!(d.pilot.given(), Some(&dest(1)));
    assert!(!d.pilot.has_keys(false) && !d.pilot.picks() && !d.pilot.covers());
    assert_eq!(d.pilot.draft().text, "");
    // Where they are is still known, for the agent to point back.
    for (slot, target) in d.pilot.targets() {
        let Source::Terminal(anchor) = &target.source else { panic!("it is of a terminal") };
        assert!(matches!(terminal::look(&d.term, anchor), terminal::Look::Shown(_)), "{slot:?}");
    }
    assert_eq!(d.pilot.targets().count(), 2);
    // Nothing brings it back to be inserted again.
    d.pilot.change(Slot::A);
    assert!(!d.pilot.uncover() && d.pilot.given().is_some());
}

#[test]
fn the_review_scrolls_and_stops_at_its_ends() {
    let mut d = Draft::new(&[dest(1)]);
    assert!(!d.pilot.scroll(1, (30, 10)), "nothing shows");
    d.enter(LATER);
    let top = |d: &Draft| d.pilot.reviewed().unwrap().top();
    assert!(d.pilot.scroll(12, (30, 10)) && top(&d) == 12);
    assert!(d.pilot.scroll(12, (30, 10)) && top(&d) == 20);
    assert!(!d.pilot.scroll(1, (30, 10)));
    assert!(d.pilot.scroll(-99, (30, 10)) && top(&d) == 0);
    assert!(!d.pilot.scroll(5, (4, 4)));
}

#[test]
fn what_is_taken_out_of_a_target_is_not_shared() {
    let (cmd, none) = (Mods { cmd: true, ..Mods::default() }, Mods::default());
    let mut d = Draft::new(&[dest(1)]);
    d.pilot.change(Slot::A);
    assert_eq!(d.pilot.changing().map(|(part, field)| (part, field.text.as_str())), Some((Part::Target(Slot::A), "first error")));
    assert_eq!(d.enter(LATER), Next::Nothing, "Return is a line of the text");
    d.pilot.put_caret("first".len());
    assert_eq!(d.pilot.text_key(&Key::Backspace, cmd), TextUse::Changed);
    assert_eq!(d.pilot.text_key(&Key::Char("an".into()), none), TextUse::Changed);
    d.pilot.insert_text("\u{1b}[31mother\u{1b}[201~\r\n");
    assert_eq!((d.pilot.text_key(&Key::Char("v".into()), cmd), d.pilot.text_key(&Key::Tab, none)), (TextUse::Paste, TextUse::Pass));
    // It counts as it is written, whatever closes the field.
    assert!(d.pilot.uncover());
    assert!(!d.pilot.payload().text().contains("first"));
    assert_eq!((d.enter(LATER), d.enter(LATER)), (Next::Review, Next::Given));
    assert!(d.sent[0].1.contains("Target A · terminal · another\n> another\n>  error\nTo highlight A "), "{}", d.sent[0].1);
}

#[test]
fn what_was_picked_can_be_shared_after_all() {
    let mut d = Draft::new(&[dest(1)]);
    let before = d.pilot.payload();
    d.pilot.change(Slot::A);
    d.pilot.put_caret("first".len());
    d.pilot.text_key(&Key::Backspace, Mods { cmd: true, ..Mods::default() });
    assert!(d.pilot.target(Slot::A).unwrap().changed() && d.pilot.payload() != before);
    // The lines around it would bring back what was taken out.
    assert_eq!(d.pilot.target(Slot::A).unwrap().around(), None);
    assert!(!terminal::turn_around(&mut d.term, d.pilot.target_mut(Slot::A).unwrap()));
    d.pilot.change(Slot::A);
    d.pilot.restore();
    assert_eq!(d.pilot.changing().unwrap().1.text, "first error");
    assert!(d.pilot.payload() == before && !d.pilot.target(Slot::A).unwrap().changed());
}

#[test]
fn a_word_that_is_composed_counts_when_a_button_is_clicked() {
    let mut d = Draft::new(&[dest(1)]);
    d.pilot.ime(&Ime::Preedit(" lỗi".into(), None));
    assert!(d.pilot.composing() && d.pilot.settle() && !d.pilot.composing());
    assert!(d.pilot.payload().text().starts_with("why? lỗi\n"));
    // In the text of a target too.
    d.pilot.change(Slot::B);
    d.pilot.ime(&Ime::Preedit("sửa ".into(), None));
    assert!(d.pilot.composing() && d.pilot.settle());
    assert!(d.pilot.payload().text().ends_with("> sửa second error"));
    assert!(!d.pilot.settle());
}

#[test]
fn a_reference_counts_from_when_the_text_went_and_not_before() {
    let mut d = Draft::new(&[dest(1)]);
    // What is copied has none, before the review and in it.
    assert!(refs(d.pilot.payload().text()).is_empty());
    assert_eq!(d.enter(LATER), Next::Review);
    let read = |d: &Draft| refs(d.pilot.reviewed().unwrap().text().text()).into_iter().map(|r| Ref::parse(r).unwrap()).collect::<Vec<_>>();
    let first = read(&d);
    assert_eq!(first.len(), 2);
    assert!(refs(d.pilot.payload().text()).is_empty() && d.pilot.reply().is_none());
    // It could not go: they still count for nothing.
    assert_eq!(d.enter_with(LATER, true, Err(Refused::Busy)), Next::Refused(Refused::Busy));
    assert!(d.pilot.reply().is_none());
    // Shown again after a change of the draft, it has others.
    assert!(d.pilot.uncover());
    d.pilot.edit(Edit::Insert(" now".into()));
    assert_eq!(d.enter(LATER), Next::Review);
    let second = read(&d);
    assert_eq!(d.enter(LATER), Next::Given);
    assert_eq!(refs(&d.sent[0].1), second.iter().map(Ref::as_str).collect::<Vec<_>>());
    let (reply, now) = (d.pilot.reply().unwrap(), d.now);
    assert_eq!(second.iter().map(|r| reply.slot(r, now)).collect::<Vec<_>>(), [Some(Slot::A), Some(Slot::B)]);
    assert!(first.iter().all(|r| reply.slot(r, now).is_none()), "nobody was sent these");
}

#[test]
fn a_request_without_a_target_has_no_reference() {
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("what now?".into()));
    let now = Instant::now();
    pilot.agents_are(vec![dest(1)], now);
    assert_eq!(pilot.next(now, true, |_, _| -> Result<(), Refused> { panic!("it is shown first") }), Next::Review);
    assert_eq!(pilot.reviewed().unwrap().text().text(), "what now?");
}

/// A draft that `d` sent and of which nothing is known yet: tells what became
/// of it with the cell.
fn sent(d: &mut Draft) -> std::rc::Rc<std::cell::Cell<Option<Result<(), Refused>>>> {
    let came = std::rc::Rc::<std::cell::Cell<_>>::default();
    let (tells, count) = (came.clone(), &mut d.sent);
    d.now += LATER;
    let did = d.pilot.next(d.now, true, |to, text| {
        count.push((to.agent.pane, text.text().into()));
        Ok(Way::new(move || tells.get()))
    });
    assert_eq!(did, Next::Goes);
    came
}

#[test]
fn while_it_goes_nothing_about_it_changes() {
    let mut d = Draft::new(&[dest(1), dest(2)]);
    d.pilot.choose(dest(1).agent);
    assert_eq!(d.enter(LATER), Next::Review);
    let was = d.pilot.payload();
    let came = sent(&mut d);
    let shown = d.sent[0].1.clone();
    // Another Return, from a finger or from a key that is held.
    assert_eq!((d.enter(LATER), d.enter(SOON)), (Next::Nothing, Next::Nothing));
    d.pilot.edit(Edit::Insert("more".into()));
    d.pilot.ime(&Ime::Commit("more".into()));
    assert_eq!(d.pilot.pick(PANE, &mut d.term, Point::new(2, 0)), Picked::Nothing);
    assert!(d.pilot.remove(Slot::A).is_none() && d.pilot.target_mut(Slot::A).is_none());
    d.pilot.change(Slot::A);
    d.pilot.choose(dest(2).agent);
    assert_eq!(d.pilot.listen(1, crate::voice::Mode::Free), crate::voice::Do::Nothing);
    d.pilot.uncover();
    assert!(d.pilot.goes() && d.pilot.reply().is_none());
    assert_eq!((d.pilot.reviewed().unwrap().text().text(), d.pilot.payload().text()), (shown.as_str(), was.text()));
    assert_eq!(d.pilot.went(d.now, |_, why| why), None);
    came.set(Some(Ok(())));
    assert_eq!(d.pilot.went(d.now, |_, why| why), Some(Next::Given));
    assert_eq!((d.pilot.given().unwrap().agent, d.sent.len()), (dest(1).agent, 1));
    assert_eq!(d.pilot.went(d.now, |_, why| why), None, "it is told once");
    assert!(d.pilot.bounced(d.now + SOON), "a Return that waited for it is one too many");
}

#[test]
fn what_comes_back_is_kept_with_the_reason() {
    let mut d = Draft::new(&[dest(1)]);
    assert_eq!(d.enter(LATER), Next::Review);
    let was = d.pilot.payload();
    let came = sent(&mut d);
    came.set(Some(Err(Refused::Ended)));
    assert_eq!(d.pilot.went(d.now, |to, _| if to.agent.pane == 1 { Refused::Closed } else { Refused::Busy }), Some(Next::Refused(Refused::Closed)));
    assert_eq!((d.pilot.payload().text(), d.pilot.reviewed().unwrap().refused()), (was.text(), Some(Refused::Closed)));
    // As shown, it may go another time.
    let came = sent(&mut d);
    assert_eq!((d.sent.len(), d.sent[0] == d.sent[1], d.pilot.reviewed().unwrap().refused()), (2, true, None));
    // What it points at moves meanwhile: what comes back is shown anew first.
    d.pilot.follow(|t| t.rename("was elsewhere".into()));
    came.set(Some(Err(Refused::Busy)));
    assert_eq!(d.pilot.went(d.now, |_, why| why), Some(Next::Refused(Refused::Busy)));
    assert_eq!((d.enter(LATER), d.sent.len()), (Next::Review, 2));
    assert!(d.pilot.reviewed().unwrap().text().text().contains("was elsewhere"));
    assert_eq!((d.enter(LATER), d.sent.len()), (Next::Given, 3));
}

/// What the agent has read of one that came back is said for as long as it is
/// shown, and not of an agent whose prompt is gone.
#[test]
fn a_part_that_is_in_the_prompt_already_is_said() {
    let mut d = Draft::new(&[dest(1)]);
    assert_eq!(d.enter(LATER), Next::Review);
    let mut comes_back = |why, part| {
        d.now += LATER;
        let way = move || Way::new(move || Some(Err(why))).leaving(move || part);
        assert_eq!(d.pilot.next(d.now, true, |_, _| Ok(way())), Next::Refused(why));
        d.pilot.reviewed().unwrap().is_there_in_part()
    };
    assert!(!comes_back(Refused::Busy, false));
    assert!(comes_back(Refused::Busy, true));
    assert!(comes_back(Refused::Busy, false), "it is there from before");
    assert!(!comes_back(Refused::Ended, true));
    d.pilot.uncover();
    assert_eq!(d.enter(LATER), Next::Review);
    assert!(!d.pilot.reviewed().unwrap().is_there_in_part());
}

/// The draft is made again without the person, as when a finding it asks to repair
/// or the place of a target is another now. The part is in the prompt still.
#[test]
fn a_part_is_said_also_of_a_draft_that_is_made_again() {
    let about = |text: &str| Request::new("One", text).about(Repairs { findings: Vec::new(), several: false });
    let mut d = Draft::new(&[dest(1), dest(2)]);
    d.pilot.choose(dest(1).agent);
    d.pilot.ask_for(about("# Repair 1 finding"));
    assert_eq!(d.enter(LATER), Next::Review);
    let comes_back = |d: &mut Draft, part| {
        d.now += LATER;
        let way = Way::new(|| Some(Err(Refused::Busy))).leaving(move || part);
        assert_eq!(d.pilot.next(d.now, true, |_, _| Ok(way)), Next::Refused(Refused::Busy));
    };
    let says = |d: &Draft| d.pilot.reviewed().map(|r| (r.refused(), r.is_there_in_part()));
    comes_back(&mut d, true);
    assert!(d.pilot.make_again("One", "# Repair 1 finding, moved"));
    assert_eq!(says(&d), None, "it is to be shown again");
    assert_eq!((d.enter(LATER), says(&d)), (Next::Review, Some((Some(Refused::Busy), true))));
    assert!(d.pilot.reviewed().unwrap().text().text().contains("finding, moved"));
    // The next try is refused with nothing read, and then a target is elsewhere.
    comes_back(&mut d, false);
    d.pilot.follow(|t| t.rename("was elsewhere".into()));
    assert_eq!((d.enter(LATER), says(&d)), (Next::Review, Some((Some(Refused::Busy), true))));
    // Or it is while the draft is on its way.
    let came = sent(&mut d);
    d.pilot.follow(|t| t.rename("is back".into()));
    came.set(Some(Err(Refused::Busy)));
    assert_eq!(d.pilot.went(d.now, |_, why| why), Some(Next::Refused(Refused::Busy)));
    assert_eq!((d.enter(LATER), says(&d)), (Next::Review, Some((Some(Refused::Busy), true))));
    // Another agent has nothing of it.
    assert!(d.pilot.make_again("One", "# Repair 1 finding, again"));
    d.pilot.choose(dest(2).agent);
    assert_eq!((d.enter(LATER), says(&d)), (Next::Review, Some((None, false))));
}

#[test]
fn a_look_for_the_agents_is_one_at_a_time_and_never_older_than_what_is_known() {
    let mut pilot = Pilot::new();
    let now = Instant::now();
    pilot.agents_are(vec![dest(1)], now);
    assert_eq!(pilot.look_due(now + SEEN / 2), None);
    let first = pilot.look_due(now + SEEN).unwrap();
    // It is on its way, however many frames there are.
    assert_eq!((pilot.look_due(now + SEEN), pilot.look_due(now + SEEN * 4)), (None, None));
    // Return looked meanwhile: that is newer.
    pilot.agents_are(vec![dest(1), dest(2)], now + SEEN * 4);
    assert!(!pilot.agents_came(first, vec![dest(1)], now + SEEN * 4));
    assert_eq!(pilot.to(), To::Ask);
    // One of them ended, which shows; and then it is as it was.
    let next = pilot.look_due(now + SEEN * 5).unwrap();
    assert!(pilot.agents_came(next, vec![dest(2)], now + SEEN * 5));
    assert_eq!(pilot.to(), To::One(&dest(2)));
    let next = pilot.look_due(now + SEEN * 6).unwrap();
    assert!(!pilot.agents_came(next, vec![dest(2)], now + SEEN * 6));
    assert!(!pilot.agents_came(next, Vec::new(), now + SEEN * 6), "it was told already");
    // One that tells nothing is not waited for without end.
    let lost = pilot.look_due(now + SEEN * 7).unwrap();
    let again = pilot.look_due(now + SEEN * 7 + SLOW).unwrap();
    assert!(lost != again && !pilot.agents_came(lost, Vec::new(), now + SEEN * 8 + SLOW));
}
