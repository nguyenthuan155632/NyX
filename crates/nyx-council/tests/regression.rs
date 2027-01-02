//! The regression tests of the prototype of the design, under the same names,
//! against the rules as they are here. Of its names `t3`, `t4`, `t9` and `d9`
//! are `t2`, `t3`, `t4` and `d4` here, as names are counted.

mod common;

use std::collections::BTreeMap;

use common::*;
use nyx_council::memory::may_recall;
use nyx_council::*;
use serde_json::json;

const ALL: [&str; 4] = ["t1", "t2", "t3", "t4"];

fn objective(lab: &mut Lab, text: &str) {
    lab.person(Do::Objective { text: text.into() }).unwrap();
}

fn json_of<T: serde::Serialize>(value: T) -> String {
    serde_json::to_string(&value).unwrap()
}

/// Everything that a reader can get.
fn all_of(lab: &Lab, reader: Reader) -> String {
    let Some(seen) = lab.c.visible_to(&main(), reader) else { return String::new() };
    let notes: Vec<_> = seen.notes().into_iter().filter_map(|n| n.text).collect();
    let evidence: Vec<_> = seen.evidence().collect();
    let drafts: Vec<_> = seen.envelopes().map(|e| (seen.answers(e), seen.draft(e))).collect();
    json_of((notes, evidence, drafts, seen.decisions(), seen.turns()))
}

/// the plan of the test is approved and nothing is held
#[test]
fn the_plan_of_the_test_is_approved_and_nothing_is_held() {
    let lab = Lab::chain();
    assert!(lab.standing().is_valid(), "{:?}", lab.standing());
    assert!(lab.held().is_empty());
}

/// 1: a new objective ends the approval of every part
#[test]
fn a_new_objective_ends_the_approval_of_every_part() {
    let mut lab = Lab::chain();
    objective(&mut lab, "Second");
    let now = lab.standing();
    assert!(!now.is_valid());
    let left: Vec<_> = now.now.parts().into_keys().filter(|k| !now.changed.contains(k)).collect();
    assert_eq!(left, vec![PartId::from("target")]);
    assert_eq!(lab.held(), ALL);
}

/// 1: an old approval does not come back with the old words of the objective
#[test]
fn an_old_approval_does_not_come_back_with_the_old_words_of_the_objective() {
    let mut lab = Lab::chain();
    objective(&mut lab, "Second");
    objective(&mut lab, "First");
    assert!(!lab.standing().is_valid());
    assert_eq!(lab.held(), ALL);
}

/// 1: who signed stays, and has to confirm; then the person approves again
#[test]
fn who_signed_stays_and_has_to_confirm_then_the_person_approves_again() {
    let mut lab = Lab::chain();
    objective(&mut lab, "Second");
    assert_eq!(lab.word("d1"), Word::ToConfirm { person: false });
    assert_eq!(lab.d("d1").stance(A).unwrap().say, Say::Agree);
    assert!(!lab.settled("d1"));
    assert_eq!(code(lab.approve()), Some(Code::Held));
    for id in ["d1", "d2", "d3", "d4"] {
        lab.agree(id);
    }
    assert!(lab.settled("d1"));
    assert!(!lab.standing().is_valid());
    lab.approve().unwrap();
    assert!(lab.standing().is_valid());
    assert!(lab.held().is_empty());
}

/// 1: what the person decided only the person confirms
#[test]
fn what_the_person_decided_only_the_person_confirms() {
    let mut lab = Lab::chain();
    lab.rule("d4", true).unwrap();
    if !lab.standing().is_valid() {
        lab.approve().unwrap();
    }
    objective(&mut lab, "Second");
    lab.agree("d4");
    assert!(!lab.settled("d4"));
    let revision = lab.rev("d4");
    lab.person(Do::Confirm { decision: d("d4"), revision }).unwrap();
    assert!(lab.settled("d4"));
}

fn proposal(text: &str) -> Answer {
    Answer::Proposal(Proposal {
        summary: text.into(),
        claims: vec![claim(ClaimKind::Solution, text, "the way")],
        ..Proposal::default()
    })
}

/// 1: a sealed proposal for the old objective is not revealed as one for the new
#[test]
fn a_sealed_proposal_for_the_old_objective_is_not_revealed_as_one_for_the_new() {
    let mut start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    start.shared = true;
    let mut lab = Lab::new(start);
    lab.all_join();
    let old = lab.s().waiting(Asked::Proposal).unwrap().id.clone();
    lab.seat(A, Do::Seal { envelope: old.clone(), answer: Some(proposal("old")) }).unwrap();
    objective(&mut lab, "Second");
    let new = lab.s().waiting(Asked::Proposal).unwrap().clone();
    assert!(new.sealed.is_empty());
    assert!(!new.is_open());
    lab.seat(B, Do::Seal { envelope: new.id.clone(), answer: Some(proposal("new")) }).unwrap();
    assert!(!lab.s().envelope(&new.id).unwrap().is_open(), "a has said nothing about the new one");
    // It may say that its words hold for the new one as well.
    lab.seat(A, Do::Seal { envelope: new.id.clone(), answer: None }).unwrap();
    assert!(lab.s().envelope(&new.id).unwrap().is_open());
}

/// 2: a new wording reaches what rests on it, at any depth, and nothing else
#[test]
fn a_new_wording_reaches_what_rests_on_it_at_any_depth_and_nothing_else() {
    let mut lab = Lab::chain();
    lab.reword(A, "d1", "other").unwrap();
    lab.agree("d1");
    assert_eq!(["d1", "d2", "d3", "d4"].map(|d| lab.settled(d)), [true, false, false, true]);
    assert_eq!(lab.changed(), ["d1", "d2", "d3", "t1", "t2", "t3"]);
    assert_eq!(lab.held(), ["t1", "t2", "t3"]);
}

/// 2: reopening holds tasks at any depth, and the same words again let them go
#[test]
fn reopening_holds_tasks_at_any_depth_and_the_same_words_again_let_them_go() {
    let mut lab = Lab::chain();
    lab.reopen("d1").unwrap();
    assert_eq!(lab.held(), ["t1", "t2", "t3"]);
    assert_eq!(lab.waits(), ["d1", "d2", "d3", "t1", "t2", "t3"]);
    assert!(lab.changed().is_empty());
    lab.agree("d1");
    assert!(lab.held().is_empty());
    assert!(lab.standing().is_valid());
}

/// 2: a shaken decision holds them as well
#[test]
fn a_shaken_decision_holds_them_as_well() {
    let mut lab = Lab::chain();
    let watch = Watch::Files(vec!["src/b/x.rs".into()]);
    let links = Links { wires: Some(vec![watch.clone()]), ..Links::default() };
    lab.person(Do::Link { decision: d("d2"), links }).unwrap();
    lab.nyx(Do::Trip { decision: d("d2"), watch, why: "test failed".into() }).unwrap();
    assert_eq!(lab.held(), ["t2", "t3"]);
}

/// 2: a held task neither starts nor ends, another one does
#[test]
fn a_held_task_neither_starts_nor_ends_another_one_does() {
    let mut lab = Lab::chain();
    lab.reopen("d1").unwrap();
    assert_eq!(code(lab.take("t2")), Some(Code::Held));
    lab.take("t4").unwrap();
    use TaskState::{Ready, Running};
    assert_eq!(lab.states(), [Ready, Ready, Ready, Running]);

    let mut lab = Lab::chain();
    lab.take("t1").unwrap();
    lab.reopen("d1").unwrap();
    assert_eq!(code(lab.done("t1")), Some(Code::Held));
}

/// 2: a done task whose ground changed is not joined
#[test]
fn a_done_task_whose_ground_changed_is_not_joined() {
    let mut lab = Lab::chain();
    lab.build(&ALL);
    assert!(lab.may_join());
    lab.reword(A, "d2", "other").unwrap();
    lab.agree("d2");
    lab.agree("d3");
    let look = Look::of(lab.s());
    let again = |id: &str| look.is_done_for_an_old_plan(lab.s().task(&t(id)).unwrap());
    assert!(again("t2"));
    assert!(!again("t4"));
    assert!(!lab.may_join());
}

/// 2: a circle does not hang
#[test]
fn a_circle_does_not_hang() {
    let mut lab = Lab::chain();
    let links = Links { rests_on: Some(vec![d("d3")]), ..Links::default() };
    assert_eq!(
        code(lab.person(Do::Link { decision: d("d1"), links })),
        Some(Code::WrongUse),
        "it is refused"
    );
    // A log that has one all the same is read.
    let mut event = lab.c.log().events().last().unwrap().clone();
    event.seq += 1;
    event.body = Body::Linked {
        decision: d("d1"),
        rests_on: Some(vec![d("d3")]),
        circle: None,
        wires: None,
        suggested: None,
        wants_evidence: None,
        concern: None,
    };
    lab.c.apply(&event);
    assert_eq!(lab.standing().id.0.len(), 64);
}

/// 3: one yes and one abstention are not agreement
#[test]
fn one_yes_and_one_abstention_are_not_agreement() {
    let mut lab = Lab::chain();
    lab.reword(A, "d4", "n").unwrap();
    lab.stand(A, "d4", Say::Agree).unwrap();
    lab.stand(B, "d4", Say::Abstain).unwrap();
    assert!(matches!(lab.word("d4"), Word::Abstains(_)), "{:?}", lab.word("d4"));
    assert!(!lab.settled("d4"));
    assert_eq!(code(lab.approve()), Some(Code::Held));
}

/// 3: two abstentions are open; with a decision of the person it is theirs, not agreed
#[test]
fn two_abstentions_are_open_with_a_decision_of_the_person_it_is_theirs_not_agreed() {
    let mut lab = Lab::chain();
    lab.reword(A, "d4", "n").unwrap();
    lab.stand(A, "d4", Say::Abstain).unwrap();
    lab.stand(B, "d4", Say::Abstain).unwrap();
    assert!(!lab.settled("d4"));
    assert!(!matches!(lab.word("d4"), Word::Agreed { .. }));
    lab.rule("d4", true).unwrap();
    assert!(matches!(lab.word("d4"), Word::Yours { .. }));
    lab.stand(A, "d4", Say::Agree).unwrap();
    assert!(matches!(lab.word("d4"), Word::Yours { .. }));
}

/// 3: an abstention does not close a reopened point
#[test]
fn an_abstention_does_not_close_a_reopened_point() {
    let mut lab = Lab::chain();
    lab.reopen("d4").unwrap();
    lab.stand(A, "d4", Say::Agree).unwrap();
    lab.stand(B, "d4", Say::Abstain).unwrap();
    assert!(!lab.settled("d4"));
}

/// A whisper to `b`, something that it sealed, and evidence of it that is
/// private.
fn secrets() -> Lab {
    let mut lab = Lab::chain();
    let text = "SECRET whisper".to_owned();
    lab.person(Do::Whisper { to: B, text, about: None }).unwrap();
    lab.reopen("d4").unwrap();
    lab.person(Do::AskSealed {
        asks: Asked::Opinion,
        about: Some(d("d4")),
        question: "Which?".into(),
        from: vec![A, B],
        opens: Opens::AllIn,
    })
    .unwrap();
    let envelope = lab.s().waiting(Asked::Opinion).unwrap().id.clone();
    let answer = Answer::Opinion {
        choice: "SECRET choice".into(),
        why: "SECRET why".into(),
        confidence: None,
        say: None,
        reason: None,
        because: Vec::new(),
    };
    lab.seat(B, Do::Seal { envelope, answer: Some(answer) }).unwrap();
    lab.seat(B, Do::Attach(Evidence { private: true, ..evidence("SECRET file") })).unwrap();
    lab.seat(A, Do::Attach(evidence("shared"))).unwrap();
    lab
}

fn known(lab: &mut Lab, sure: Sure) {
    lab.nyx(Do::Known { seat: B, sure }).unwrap();
}

/// 4: known by its own word only: no whisper, no sealed answer, no private evidence
#[test]
fn known_by_its_own_word_only_no_whisper_no_sealed_answer_no_private_evidence() {
    let mut lab = secrets();
    let own = all_of(&lab, Reader::Seat(B, Sure::Client));
    for word in ["SECRET whisper", "SECRET choice", "SECRET file"] {
        assert!(own.contains(word), "{word}");
    }
    known(&mut lab, Sure::Typed);
    for sure in [Sure::Client, Sure::Typed] {
        let all = all_of(&lab, Reader::Seat(B, sure));
        assert!(!all.contains("SECRET"), "{all}");
        let seen = lab.c.visible_to(&main(), Reader::Seat(B, sure)).unwrap();
        let titles: Vec<_> = seen.evidence().map(|e| e.title.clone()).collect();
        assert_eq!(titles, ["shared"]);
        assert_eq!(seen.decisions().len(), 4);
    }
}

/// 4: the other seat and a seat that does not exist see none of it
#[test]
fn the_other_seat_and_a_seat_that_does_not_exist_see_none_of_it() {
    let lab = secrets();
    let z = SeatId::parse("e").unwrap();
    for reader in [Reader::Seat(A, Sure::Client), Reader::Seat(z, Sure::Client), Reader::Nobody] {
        assert!(!all_of(&lab, reader).contains("SECRET"));
    }
}

/// 4: its signature waits for the person, and is not counted before
#[test]
fn its_signature_waits_for_the_person_and_is_not_counted_before() {
    let mut lab = Lab::chain();
    lab.reword(A, "d4", "n").unwrap();
    lab.stand(A, "d4", Say::Agree).unwrap();
    known(&mut lab, Sure::Typed);
    lab.stand(B, "d4", Say::Agree).unwrap();
    assert!(!lab.settled("d4"));
    assert_eq!(lab.s().unsure.len(), 1);
    let id = lab.s().unsure[0].id.clone();
    lab.person(Do::Vouch { id, yes: true }).unwrap();
    assert!(lab.settled("d4"));
    assert!(lab.s().unsure.is_empty());
}

/// 4: a private word is not sent to who is not known
#[test]
fn a_private_word_is_not_sent_to_who_is_not_known() {
    let mut lab = Lab::chain();
    known(&mut lab, Sure::Typed);
    let did = lab.person(Do::Whisper { to: B, text: "hello".into(), about: None });
    assert!(did.is_err());
    assert!(lab.s().notes.is_empty());
}

fn land(lab: &mut Lab) -> Did {
    let landing = lab.landing().unwrap();
    lab.person(Do::Land(landing))
}

/// 5: the target moved in no file of the plan: the approval holds, and it is joined again
#[test]
fn the_target_moved_in_no_file_of_the_plan_the_approval_holds_and_it_is_joined_again() {
    let mut lab = Lab::chain();
    lab.build(&ALL);
    lab.join("j1").unwrap();
    assert!(land(&mut lab.copy()).is_ok());
    lab.moved("aaaa", &["README.md"], false).unwrap();
    assert!(lab.standing().is_valid());
    assert!(land(&mut lab).is_err());
    lab.join("j2").unwrap();
    land(&mut lab).unwrap();
}

/// 5: moved in files of a task: that task and what needs it, no other
#[test]
fn moved_in_files_of_a_task_that_task_and_what_needs_it_no_other() {
    let mut lab = Lab::chain();
    lab.moved("aaaa", &["src/b/x.rs"], false).unwrap();
    assert_eq!(lab.changed(), ["t2", "t3"]);
    assert_eq!(lab.held(), ["t2", "t3"]);
}

/// 5: rewritten: nothing of the approval holds
#[test]
fn rewritten_nothing_of_the_approval_holds() {
    let mut lab = Lab::chain();
    lab.moved("aaaa", &[], true).unwrap();
    assert_eq!(lab.held(), ALL);
    let changed = lab.changed();
    assert!(changed.contains(&"target".to_owned()) && changed.contains(&"checks".to_owned()));
}

fn target(lab: &mut Lab, name: &str, contains_base: bool) {
    lab.person(Do::NameTarget {
        name: name.into(),
        tip: "t".into(),
        contains_base,
        files: Vec::new(),
    })
    .unwrap();
}

/// 5: another branch to land on: building goes on, joining and landing do not
#[test]
fn another_branch_to_land_on_building_goes_on_joining_and_landing_do_not() {
    let mut lab = Lab::chain();
    target(&mut lab, "refs/heads/release", true);
    assert_eq!(lab.changed(), ["target"]);
    assert!(lab.held().is_empty());
    lab.build(&ALL);
    assert!(!lab.may_join());
}

/// 5: another branch that does not have the base: all of it
#[test]
fn another_branch_that_does_not_have_the_base_all_of_it() {
    let mut lab = Lab::chain();
    target(&mut lab, "refs/heads/old", false);
    assert_eq!(lab.held(), ALL);
}

fn files(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    all.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn tree(parent: &str, head: &[(&str, &str)], index: &[(&str, &str)]) -> Tree<String> {
    Tree { parent: parent.into(), head: files(head), index: files(index) }
}

/// 6: a commit has the approved contents only; staged and unstaged work stays
#[test]
fn a_commit_has_the_approved_contents_only_staged_and_unstaged_work_stays() {
    let before = tree(
        "p",
        &[("a", "1"), ("b", "1"), ("c", "1"), ("d", "1")],
        &[("a", "1"), ("b", "staged"), ("c", "1"), ("d", "1"), ("n", "new")],
    );
    let approved = [("a".to_owned(), Some("2".to_owned())), ("d".to_owned(), None)].into();
    // Files in the folder are not even an argument of it.
    let after = commit_only(&before, &"p".into(), &approved).unwrap();
    assert_eq!(after.head, files(&[("a", "2"), ("b", "1"), ("c", "1")]));
    assert_eq!(after.index, files(&[("a", "2"), ("b", "staged"), ("c", "1"), ("n", "new")]));
}

/// 6: other contents staged in the same file stay staged
#[test]
fn other_contents_staged_in_the_same_file_stay_staged() {
    let before = tree("p", &[("a", "1")], &[("a", "mine")]);
    let after = commit_only(&before, &"p".into(), &[("a".to_owned(), Some("2".to_owned()))].into())
        .unwrap();
    assert_eq!(after.head, files(&[("a", "2")]));
    assert_eq!(after.index, files(&[("a", "mine")]));
}

/// 6: nothing is committed on another parent than the approved one
#[test]
fn nothing_is_committed_on_another_parent_than_the_approved_one() {
    let did = commit_only(&tree("q", &[], &[]), &"p".into(), &BTreeMap::new());
    assert_eq!(did, Err(ParentMoved));

    let mut lab = committing(true);
    let begin = |parent: &str| Do::CommitBegin {
        task: t("t1"),
        parent: parent.into(),
        files: blobs(),
        tree: "tree".into(),
    };
    assert_eq!(code(lab.nyx(begin("q"))), Some(Code::ParentMoved));
    lab.nyx(begin("p")).unwrap();
}

fn blobs() -> BTreeMap<String, Option<Blob>> {
    let blob = Blob { mode: "100644".into(), blob: "b1".into() };
    [("src/a/x.rs".to_owned(), Some(blob))].into()
}

/// A task that is done and not committed, and the approval of its commit.
fn committing(on: bool) -> Lab {
    let mut start = Start::new("First", Mode::Build, &[AgentKind::Claude, AgentKind::Codex]);
    start.alone = Some(false);
    start.shared = true;
    start.commits_for_seats = on;
    let mut lab = Lab::new(start);
    lab.all_join();
    lab.add("d1", &[]);
    lab.agree("d1");
    lab.task("t1", &["d1"], &[], A, "src/a");
    lab.approve().unwrap();
    lab.take("t1").unwrap();
    lab.seat(A, Do::Done { task: t("t1"), files: vec!["src/a/x.rs".into()] }).unwrap();
    let did = lab.person(Do::ApproveCommit {
        task: t("t1"),
        parent: "p".into(),
        files: blobs(),
        message: "Add x".into(),
    });
    assert_eq!(did.is_ok(), on);
    lab
}

/// 6: off unless it was turned on for this Council
#[test]
fn off_unless_it_was_turned_on_for_this_council() {
    assert!(!Lab::chain().c.start.as_ref().unwrap().commits_for_seats);
    committing(false);
}

/// An inbox of `b` with so many questions, and of files that only have to be read.
fn boxed(questions: usize, files: usize) -> Lab {
    let mut lab = Lab::talking(Mode::Debate);
    // All that waits from the start is out of the way.
    lab.inbox(B, None);
    let page = lab.inbox(B, None)["page"].as_str().map(str::to_owned);
    lab.inbox(B, page.as_deref());
    for n in 0..questions {
        question(&mut lab, n);
    }
    for n in 0..files {
        lab.seat(A, Do::Attach(evidence(&format!("file {n}")))).unwrap();
    }
    lab
}

fn question(lab: &mut Lab, n: usize) {
    let last = lab.c.log().events().last().unwrap().clone();
    let body = Body::AskedFor {
        id: format!("s{}", 100 + n).as_str().into(),
        asks: Asked::Objection,
        about: None,
        from: vec![B],
        opens: Opens::AllIn,
        question: format!("question {n}"),
        each: BTreeMap::new(),
        round: 0,
    };
    lab.c.apply(&Event { seq: last.seq + 1, by: Actor::Nyx, body, ..last });
}

/// 7: 30 open questions do not keep a later item away
#[test]
fn thirty_open_questions_do_not_keep_a_later_item_away() {
    let mut lab = boxed(30, 5);
    let mut seen = Vec::new();
    let mut page = lab.inbox(B, None);
    for _ in 0..20 {
        let Some(id) = page["page"].as_str().map(str::to_owned) else { break };
        seen.extend(page["items"].as_array().unwrap().iter().map(|i| i["id"].to_string()));
        page = lab.inbox(B, Some(&id));
    }
    let n = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!((n, seen.len()), (35, 35));
    assert_eq!(page["due"], 30);
    assert_eq!(page["page"], json!(null));
    assert_eq!(page["still"].as_array().unwrap().len(), 12);
    question(&mut lab, 99);
    let page = lab.inbox(B, None);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["question"], "question 99");
}

/// 7: each page has room for what only has to be read
#[test]
fn each_page_has_room_for_what_only_has_to_be_read() {
    let page = boxed(30, 5).inbox(B, None);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 12);
    assert_eq!(items.iter().filter(|i| i["need"] == "read").count(), 3);
}

/// 7: without an ack the same page comes again, and nothing is lost
#[test]
fn without_an_ack_the_same_page_comes_again_and_nothing_is_lost() {
    let mut lab = boxed(20, 0);
    let first = lab.inbox(B, None);
    let second = lab.inbox(B, Some("pg_other"));
    assert_eq!(first["page"], second["page"]);
    assert_eq!(first["items"], second["items"]);
    assert_eq!(second["more"], 8);
}

/// decision: memory needs the project and the company, each by itself is not enough
#[test]
fn memory_needs_the_project_and_the_company_each_by_itself_is_not_enough() {
    use nyx_council::memory::{Given, Grants};
    let claude = occupant(AgentKind::Claude, "s");
    let given = || Given { by: Person::Window, at: 1 };
    let grants = |project: bool, companies: &[Company]| Grants {
        project: project.then(given),
        companies: companies.iter().map(|c| (*c, given())).collect(),
    };
    use Company::{Anthropic, OpenAi};
    let all = [
        grants(false, &[]),
        grants(true, &[]),
        grants(false, &[Anthropic]),
        grants(true, &[OpenAi]),
        grants(true, &[Anthropic]),
    ];
    let may: Vec<bool> = all.iter().map(|g| g.may(&claude, Sure::Client, false)).collect();
    assert_eq!(may, [false, false, false, false, true]);
    assert!(!all[4].may(&claude, Sure::Client, true), "never while sealed");
    assert!(!may_recall(true, true, Sure::Typed, false));
}

/// decision: waking needs consent and ends at its limit
#[test]
fn waking_needs_consent_and_ends_at_its_limit() {
    let mut lab = Lab::chain();
    lab.ring(&[A], "main").unwrap();
    lab.wake(None, Some(1)).unwrap();
    assert_eq!(code(lab.ring(&[A], "main")), Some(Code::Limit));
    lab.wake(Some(false), Some(5)).unwrap();
    assert_eq!(code(lab.ring(&[A], "main")), Some(Code::NotAllowed));
}

/// decision: at the limit the news waits, and is not lost
#[test]
fn at_the_limit_the_news_waits_and_is_not_lost() {
    let mut lab = Lab::chain();
    lab.wake(None, Some(0)).unwrap();
    lab.reword(A, "d4", "n").unwrap();
    assert!(lab.ring(&[B], "main").is_err());
    let page = lab.inbox(B, None);
    let items = page["items"].as_array().unwrap();
    assert!(items.iter().any(|i| i["need"] == "sign" && i["text"] == "n"), "{page}");
}

fn used(lab: &Lab) -> usize {
    lab.c.wakes.used.len()
}

/// 2.1 wake: one limit for the whole Council, in every branch
#[test]
fn one_limit_for_the_whole_council_in_every_branch() {
    let mut lab = Lab::chain();
    lab.wake(None, Some(1)).unwrap();
    let f1 = lab.forked();
    lab.ring(&[A], "main").unwrap();
    assert_eq!(code(lab.ring(&[B], &f1)), Some(Code::Limit));
    assert_eq!(used(&lab), 1);
}

/// 2.1 wake: requests from three branches at once get what is left, in the order they came
#[test]
fn requests_from_three_branches_at_once_get_what_is_left_in_the_order_they_came() {
    let mut lab = Lab::chain();
    lab.wake(None, Some(2)).unwrap();
    let (f1, f2) = (lab.forked(), lab.forked());
    let all = [(&f2[..], &[A][..]), ("main", &[A, B]), (&f1, &[B]), ("main", &[A])];
    let got: Vec<bool> = all.iter().map(|(b, seats)| lab.ring(seats, b).is_ok()).collect();
    assert_eq!(got, [true, false, true, false]);
    assert_eq!(used(&lab), 2);
}

/// 2.1 wake: consent taken back in one branch ends waking in all, also in one made from the past
#[test]
fn consent_taken_back_in_one_branch_ends_waking_in_all_also_in_one_made_from_the_past() {
    let mut lab = Lab::chain();
    let past = lab.c.seq - 3;
    let f1 = lab.forked();
    let off = Do::Wakes { allowed: Some(false), limit: None, seats: None };
    lab.act_in(&f1.as_str().into(), Actor::window(), off).unwrap();
    let old = lab.forked_at(Some(past));
    for branch in ["main", &f1, &old] {
        assert_eq!(code(lab.ring(&[B], branch)), Some(Code::NotAllowed), "{branch}");
    }
    lab.wake(Some(true), None).unwrap();
    lab.ring(&[B], &old).unwrap();
    assert_eq!(used(&lab), 1);
}

/// 2.1 wake: a paused Council wakes nobody in any branch, and does again when it goes on
#[test]
fn a_paused_council_wakes_nobody_in_any_branch_and_does_again_when_it_goes_on() {
    let mut lab = Lab::chain();
    let f1 = lab.forked();
    lab.person(Do::Pause).unwrap();
    for branch in [&f1[..], "main"] {
        assert_eq!(code(lab.ring(&[A], branch)), Some(Code::Paused));
    }
    assert_eq!(used(&lab), 0);
    lab.act_in(&f1.as_str().into(), Actor::window(), Do::Resume).unwrap();
    lab.ring(&[A], "main").unwrap();
    assert!(!lab.c.paused);
}

/// 2.1 wake: looking at the past shows the consent of then and changes nothing
#[test]
fn looking_at_the_past_shows_the_consent_of_then_and_changes_nothing() {
    let mut lab = Lab::chain();
    let at = lab.c.seq;
    lab.wake(Some(false), None).unwrap();
    let before = lab.c.snapshot();
    assert!(Council::at(lab.c.log(), main(), at).head().wakes.allowed);
    assert!(!lab.c.wakes.allowed);
    assert_eq!(lab.c.snapshot(), before);
}

/// 2.1 wake: a used wake changes no approval
#[test]
fn a_used_wake_changes_no_approval() {
    let mut lab = Lab::chain();
    lab.ring(&[A, B], "main").unwrap();
    assert_eq!(used(&lab), 2);
    assert!(lab.standing().is_valid());
    assert!(lab.changed().is_empty());
}

/// 2.1 wake: a changed limit: no new task starts and nothing is joined, what runs goes on; approved again it starts
#[test]
fn a_changed_limit_no_new_task_starts_what_runs_goes_on_approved_again_it_starts() {
    use TaskState::{Done, Ready, Running};
    let mut lab = Lab::chain();
    lab.take("t4").unwrap();
    lab.wake(None, Some(40)).unwrap();
    assert!(lab.take("t1").is_err());
    lab.done("t4").unwrap();
    assert!(!lab.standing().is_valid());
    assert_eq!(lab.changed(), ["scope"]);
    assert!(lab.held().is_empty());
    assert_eq!(lab.states(), [Ready, Ready, Ready, Done]);
    assert!(!lab.may_join());
    lab.approve().unwrap();
    lab.take("t1").unwrap();
    assert!(lab.standing().is_valid());
    assert_eq!(lab.states()[0], Running);

    let mut lab = Lab::chain();
    lab.build(&ALL);
    assert!(lab.may_join());
    lab.wake(None, Some(40)).unwrap();
    assert!(!lab.may_join());
}

/// 2.1 wake: consent is part of the scope too, and a limit in a branch counts for all
#[test]
fn consent_is_part_of_the_scope_too_and_a_limit_in_a_branch_counts_for_all() {
    let mut lab = Lab::chain();
    let f1 = lab.forked();
    let five = Do::Wakes { allowed: None, limit: Some(5), seats: None };
    lab.act_in(&f1.as_str().into(), Actor::window(), five).unwrap();
    assert_eq!(lab.changed(), ["scope"]);
    assert_eq!(lab.c.wakes.limit, 5);
    lab.approve().unwrap();
    lab.wake(Some(false), None).unwrap();
    assert_eq!(lab.changed(), ["scope"]);
}

/// build: index.html is built from these parts
#[test]
fn index_html_is_built_from_these_parts() {
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/council/prototype/");
    let read = |file: &str| std::fs::read_to_string(format!("{here}{file}")).expect(file);
    let page = read("index.html");
    for part in ["sim.js", "memory.js", "script.js", "app.js"] {
        assert!(page.contains(&read(&format!("live/{part}"))), "{part} is newer: run build.py");
    }
}
