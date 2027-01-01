//! What a person says while Claude Code works, in the lines that 2.1.358 writes for it.

use serde_json::{Value, json};

use super::queue::Sent;
use super::*;
use crate::hook::Agent;

/// The time `ms` after the start, as a line has it and as a number.
fn time(ms: u64) -> String {
    format!("2026-12-27T15:{:02}:{:02}.{:03}Z", 20 + ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn number(ms: u64) -> Millis {
    subagent::millis(&time(ms)).unwrap()
}

fn queue(operation: &str, ms: u64, content: Option<&str>) -> Value {
    let mut line = json!({ "type": "queue-operation", "operation": operation, "timestamp": time(ms), "sessionId": "s" });
    if let Some(content) = content {
        line["content"] = content.into();
    }
    line
}

fn waits(ms: u64, text: &str) -> Value {
    queue("enqueue", ms, Some(text))
}

/// The agent takes `text` up within its turn: these two, in either order.
fn absorbed(ms: u64, text: &str) -> [Value; 2] {
    let mut remove = queue("remove", ms, Some(text));
    (remove["reason"], remove["commandUuid"], remove["deliveryId"]) = ("absorbed_mid_turn".into(), format!("c-{text}").into(), "d".into());
    [remove, attachment(ms, json!(text), json!({ "kind": "human" }))]
}

fn attachment(ms: u64, prompt: Value, origin: Value) -> Value {
    let of = prompt.as_str().unwrap_or("blocks").to_string();
    json!({ "type": "attachment", "uuid": format!("a-{of}"), "timestamp": time(ms), "isSidechain": false,
        "attachment": { "type": "queued_command", "prompt": prompt, "source_uuid": format!("c-{of}"), "delivery_id": "d", "commandMode": "prompt", "origin": origin, "humanTurn": true },
        "rendered": [{ "content": "<system-reminder>\nThe user sent a new message while you were working:\n…" }] })
}

fn user(ms: u64, source: &str, text: &str) -> Value {
    json!({ "type": "user", "uuid": format!("u-{text}"), "timestamp": time(ms), "origin": { "kind": "human" }, "promptSource": source, "message": { "role": "user", "content": text } })
}

fn says(text: &str) -> Value {
    json!({ "type": "assistant", "uuid": format!("m-{text}"), "message": { "role": "assistant", "content": [{ "type": "text", "text": text }] } })
}

fn runs(id: &str) -> [Value; 2] {
    [
        json!({ "type": "assistant", "uuid": format!("t-{id}"), "message": { "role": "assistant", "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": { "command": "sleep 9" } }] } }),
        json!({ "type": "user", "uuid": format!("r-{id}"), "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": id, "content": "ok" }] }, "toolUseResult": { "stdout": "ok", "stderr": "" } }),
    ]
}

/// A file of such lines: the place of each is its number times ten.
fn lines(of: &[Value]) -> Vec<Line> {
    of.iter().enumerate().map(|(at, line)| Line { offset: at as u64 * 10, text: line.to_string() }).collect()
}

fn read(of: &[Value]) -> Conversation {
    let mut all = Conversation::new(Agent::Claude);
    lines(of).iter().for_each(|line| drop(all.feed(line)));
    all
}

/// `> ` before a prompt, `? ` before one that waits.
fn told(all: &Conversation) -> Vec<String> {
    let one = |item: &Item| match item {
        Item::Prompt { text, queued, pictures, .. } => format!("{} {text}{}", if *queued { '?' } else { '>' }, " +picture".repeat(pictures.len())),
        Item::Message { markdown, .. } => markdown.clone(),
        Item::Step(step) => step.title.clone(),
        note => super::notice_tests::noted(note),
    };
    all.items().iter().map(one).collect()
}

/// The same whether the lines come one by one or in pages from the end, as far as what
/// is shown goes: cut anywhere, each message is there as often.
fn holds_in_pages(of: &[Value]) {
    let whole = told(&read(of));
    let sorted = |mut told: Vec<String>| {
        told.sort();
        told
    };
    for cut in 0..of.len() {
        let all = lines(of);
        let mut newer = Conversation::new(Agent::Claude);
        all[cut..].iter().for_each(|line| drop(newer.feed(line)));
        newer.prepend(&all[..cut]);
        assert_eq!(sorted(told(&newer)), sorted(whole.clone()), "cut before line {cut}");
        // And it goes on.
        let mut older = Conversation::new(Agent::Claude);
        older.prepend(&all[..cut]);
        all[cut..].iter().for_each(|line| drop(older.feed(line)));
        assert_eq!(told(&older), whole, "read on after line {cut}");
    }
}

#[test]
fn what_is_said_meanwhile_is_there_at_once_and_read_once() {
    let [call, result] = runs("t1");
    let [remove, taken] = absorbed(5_000, "Also say mango");
    let mut all = read(&[user(0, "typed", "Go"), call.clone()]);
    let feed = |all: &mut Conversation, offset, line: &Value| all.feed(&Line { offset, text: line.to_string() });
    assert_eq!(feed(&mut all, 20, &waits(1_000, "Also say mango")), [Update::Added(2)]);
    assert_eq!(told(&all), ["> Go", "Run sleep 9", "? Also say mango"]);
    let id = all.items()[2].id().to_string();
    assert_eq!(id, "queued:20");
    assert_eq!(feed(&mut all, 30, &remove), []);
    assert_eq!(feed(&mut all, 40, &result), [Update::Changed(1)]);
    assert_eq!(feed(&mut all, 50, &taken), [Update::Changed(2)]);
    assert_eq!((told(&all), all.items()[2].id()), (vec!["> Go".into(), "Ran sleep 9".into(), "> Also say mango".into()], &*id), "the same item, in its place");
    holds_in_pages(&[user(0, "typed", "Go"), call, waits(1_000, "Also say mango"), remove, result, taken, says("mango")]);
}

#[test]
fn several_are_each_there_once_also_with_the_same_words() {
    let [call, result] = runs("t1");
    let [remove_one, one] = absorbed(5_000, "one");
    let [remove_again, again] = absorbed(5_000, "one");
    let [remove_two, two] = absorbed(5_000, "two");
    // The two lines of what is taken up come in either order.
    let of = [user(0, "typed", "Go"), call, waits(1_000, "one"), waits(1_100, "two"), waits(1_200, "one"), result, one, remove_one, remove_two, two, remove_again, again, says("done")];
    assert_eq!(told(&read(&of[..8])), ["> Go", "Ran sleep 9", "> one", "? two", "? one"]);
    assert_eq!(told(&read(&of)), ["> Go", "Ran sleep 9", "> one", "> two", "> one", "done"]);
    holds_in_pages(&of);
}

#[test]
fn what_waits_until_the_turn_ends_is_the_next_prompt_and_shown_once() {
    let of = [
        user(0, "typed", "Write on rivers"),
        waits(1_000, "Say kiwi"),
        waits(1_100, "Say plum"),
        says("Rivers…"),
        queue("dequeue", 2_000, None),
        queue("dequeue", 2_000, None),
        user(2_010, "queued", "Say kiwi"),
        user(2_010, "queued", "Say plum"),
        says("kiwi plum"),
    ];
    assert_eq!(told(&read(&of[..6])), ["> Write on rivers", "? Say kiwi", "? Say plum", "Rivers…"]);
    assert_eq!(told(&read(&of)), ["> Write on rivers", "> Say kiwi", "> Say plum", "Rivers…", "kiwi plum"]);
    holds_in_pages(&of);
}

#[test]
fn a_turn_that_is_stopped_goes_on_with_what_waits() {
    let stopped = json!({ "type": "user", "uuid": "i", "timestamp": time(2_000), "interruptedMessageId": "msg", "message": { "role": "user", "content": [{ "type": "text", "text": "[Request interrupted by user]" }] } });
    let mut told_so = user(2_020, "queued", "<system-reminder>\nThe user sent their latest message while you were working…");
    told_so["isMeta"] = true.into();
    let of = [user(0, "typed", "Write on lakes"), waits(1_000, "Say pear"), queue("dequeue", 2_000, None), says("Lakes…"), stopped, user(2_010, "queued", "Say pear"), told_so, says("pear")];
    assert_eq!(told(&read(&of)), ["> Write on lakes", "> Say pear", "Lakes…", "Interrupted i: Request interrupted by user | -", "pear"]);
    holds_in_pages(&of);
}

#[test]
fn what_the_person_takes_back_goes_and_comes_as_it_was_changed() {
    let mut all = read(&[user(0, "typed", "Go"), waits(1_000, "one"), waits(1_100, "two"), says("Hm")]);
    let gone = |all: &mut Conversation, text| all.feed(&Line { offset: 90, text: queue("popAll", 2_000, Some(text)).to_string() });
    assert_eq!(gone(&mut all, "one"), [Update::Removed(1)]);
    assert_eq!(gone(&mut all, "two"), [Update::Removed(1)]);
    assert_eq!(gone(&mut all, "two"), []);
    assert_eq!(told(&all), ["> Go", "Hm"]);
    let [call, result] = runs("t1");
    let of = [
        user(0, "typed", "Go"),
        waits(1_000, "one"),
        call,
        waits(1_100, "two"),
        queue("popAll", 2_000, Some("one")),
        queue("popAll", 2_000, Some("two")),
        result,
        waits(3_000, "one\ntwo, changed"),
        queue("dequeue", 4_000, None),
        user(4_010, "queued", "one\ntwo, changed"),
    ];
    assert_eq!(told(&read(&of)), ["> Go", "Ran sleep 9", "> one\ntwo, changed"], "the result finds its step");
    holds_in_pages(&of);
}

#[test]
fn what_an_agent_that_ended_never_read_is_no_part_of_what_comes_later() {
    let of = [user(0, "typed", "Go"), waits(1_000, "Never read"), says("Hm"), user(60_000, "typed", "Go on")];
    assert_eq!(told(&read(&of[..3])), ["> Go", "? Never read", "Hm"]);
    assert_eq!(told(&read(&of)), ["> Go", "Hm", "> Go on"]);
    holds_in_pages(&of);
    // One that was taken out, and of which no line tells in the same words, was read.
    let of = [user(0, "typed", "Go"), waits(1_000, "/odd"), queue("dequeue", 2_000, None), says("Hm"), user(60_000, "typed", "Go on")];
    assert_eq!(told(&read(&of)), ["> Go", "> /odd", "Hm", "> Go on"]);
}

#[test]
fn commands_wait_too_and_so_does_what_is_none() {
    let of = [
        user(0, "typed", "Go"),
        waits(1_000, "/say mango"),
        waits(1_100, "/context"),
        waits(1_200, "/zzz"),
        waits(1_300, "ls"),
        queue("dequeue", 2_000, None),
        json!({ "type": "user", "uuid": "c", "timestamp": time(2_010), "origin": { "kind": "human" }, "message": { "role": "user", "content": "<command-message>say</command-message>\n<command-name>/say</command-name>\n<command-args>mango</command-args>" } }),
        says("mango"),
        json!({ "type": "system", "subtype": "local_command", "uuid": "d", "content": "<command-name>/context</command-name>\n<command-message>context</command-message>\n<command-args></command-args>" }),
        json!({ "type": "system", "subtype": "local_command", "uuid": "e", "content": "<local-command-stdout>9%</local-command-stdout>" }),
        json!({ "type": "system", "subtype": "informational", "uuid": "f", "content": "Unknown command: /zzz" }),
        json!({ "type": "user", "uuid": "g", "message": { "role": "user", "content": "<bash-input>ls</bash-input>" } }),
        json!({ "type": "user", "uuid": "h", "message": { "role": "user", "content": "<bash-stdout>a.rs\n</bash-stdout><bash-stderr></bash-stderr>" } }),
    ];
    assert_eq!(told(&read(&of[..5])), ["> Go", "? /say mango", "? /context", "? /zzz", "? ls"]);
    assert_eq!(told(&read(&of)), ["> Go", "> /say mango", "> /context", "> /zzz", "> ! ls", "mango", "9%", "Unknown command: /zzz", "a.rs"]);
    holds_in_pages(&of);
}

#[test]
fn a_long_text_and_a_picture_are_shown_as_in_any_prompt() {
    let long = "<pasted_content id=\"b4ac\">\nA long text\n</pasted_content id=\"b4ac\">";
    let picture = json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo=" } });
    let taken = attachment(2_000, json!([{ "type": "text", "text": "[Image #1] What is it?" }, picture]), json!({ "kind": "human" }));
    let of = [user(0, "typed", "Go"), waits(1_000, long), waits(1_100, "[Image #1] What is it?"), absorbed(2_000, long)[1].clone(), taken];
    assert_eq!(told(&read(&of[..3])), ["> Go", "? A long text", "? [Image #1] What is it?"]);
    let all = read(&of);
    assert_eq!(told(&all), ["> Go", "> A long text", "> [Image #1] What is it? +picture"]);
    let Item::Prompt { pictures, .. } = &all.items()[2] else { panic!() };
    let PicturePlace::Inline(place) = pictures[0].place.clone() else { panic!("{pictures:?}") };
    assert!(place.offset > 40, "in the line of the attachment");
    holds_in_pages(&of);
}

#[test]
fn what_others_say_to_the_agent_is_not_of_the_person() {
    let notice = "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n</task-notification>";
    let mut peer = attachment(2_000, json!("<agent-message from=\"a1\">Done</agent-message>"), json!({ "kind": "peer", "from": "a1" }));
    peer["attachment"]["isMeta"] = true.into();
    let mut task = attachment(2_000, json!(notice), json!({ "kind": "task-notification" }));
    task["attachment"]["commandMode"] = "task-notification".into();
    let mut plugin = user(3_000, "system", "Plugins: one was updated");
    plugin["origin"]["kind"] = "plugin".into();
    let of = [
        user(0, "typed", "Go"),
        waits(1_000, notice),
        waits(1_000, "<agent-message from=\"a1\">Done</agent-message>"),
        queue("enqueue", 1_000, None),
        peer,
        task,
        attachment(2_000, json!("Go on"), json!({ "kind": "auto-continuation" })),
        plugin,
        says("Hm"),
    ];
    let peer = "Agent a-<agent-message from=\"a1\">Done</agent-message>: a1 | Done";
    assert_eq!(told(&read(&of)), ["> Go", peer, "Hm"]);
}

#[test]
fn what_is_said_to_a_subagent_while_it_works_is_in_its_conversation() {
    let line = |kind: &str, text: &str| {
        let mut line = attachment(1_000, json!(text), json!({ "kind": kind }));
        (line["isSidechain"], line["attachment"]["isMeta"]) = (true.into(), (kind == "coordinator").into());
        line["attachment"].as_object_mut().unwrap().remove("commandMode");
        line
    };
    let of = lines(&[line("coordinator", "Look at b.rs too"), line("human", "And at c.rs"), line("unclassified", "3 files changed")]);
    let mut sub = Conversation::of_subagent(Agent::Claude);
    of.iter().for_each(|line| drop(sub.feed(line)));
    assert_eq!(told(&sub), ["> Look at b.rs too", "> And at c.rs"]);
    let mut all = Conversation::new(Agent::Claude);
    of.iter().for_each(|line| drop(all.feed(line)));
    assert_eq!(told(&all), [""; 0]);
}

fn sent(ms: u64, text: &str) -> Sent {
    Sent { text: text.into(), at: number(ms) }
}

/// While the hooks of a prompt run, neither it nor the words of the next are written.
#[test]
fn what_waits_without_its_words_is_shown_as_it_was_sent() {
    let phone = [sent(0, "Go"), sent(900, "And grape"), sent(1_400, "And melon")];
    let of = [
        queue("enqueue", 1_000, None),
        queue("enqueue", 1_500, None),
        user(50, "typed", "Go"),
        says("over"),
        queue("dequeue", 5_000, None),
        queue("dequeue", 5_000, None),
        user(5_010, "queued", "And grape"),
        user(5_010, "queued", "And melon"),
    ];
    let mut all = read(&of[..2]);
    assert_eq!(all.sent(&phone), [], "the prompt before them comes first");
    let line = |at: usize| Line { offset: at as u64 * 10, text: of[at].to_string() };
    all.feed(&line(2));
    assert_eq!(all.sent(&phone), [Update::Added(1), Update::Added(2)]);
    assert_eq!(all.sent(&phone), [], "once");
    assert_eq!(told(&all), ["> Go", "? And grape", "? And melon"]);
    (3..of.len()).for_each(|at| drop(all.feed(&line(at))));
    assert_eq!(all.sent(&phone), []);
    assert_eq!(told(&all), ["> Go", "> And grape", "> And melon", "over"]);
    assert_eq!(told(&read(&of)), ["> Go", "over", "> And grape", "> And melon"], "nobody knew the words before");
}

#[test]
fn nothing_is_shown_that_the_agent_did_not_get() {
    let mut all = read(&[user(0, "typed", "Go"), says("Hm")]);
    assert_eq!(all.sent(&[sent(500, "Lost")]), [], "no line says that something waits");
    // Another one was typed at the Mac, long after or before that was sent.
    let mut all = read(&[queue("enqueue", 9_000, None), queue("enqueue", 200, None), user(0, "typed", "Go")]);
    assert_eq!(all.sent(&[sent(500, "Lost"), sent(100, "Go")]), []);
    // One whose words come after all: it is that one.
    let mut all = read(&[queue("enqueue", 1_000, None), user(0, "typed", "Go")]);
    assert_eq!(all.sent(&[sent(900, "Mine")]), [Update::Added(1)]);
    assert_eq!(all.feed(&Line { offset: 90, text: waits(1_050, "Mine").to_string() }), []);
    assert_eq!(told(&all), ["> Go", "? Mine"]);
    // A picture has a number that only the agent knows.
    let taken = attachment(2_000, json!("[Image #7] Mine"), json!({ "kind": "human" }));
    let mut all = read(&[queue("enqueue", 1_000, None), user(0, "typed", "Go")]);
    all.sent(&[sent(900, "[Image #1] Mine")]);
    all.feed(&Line { offset: 90, text: taken.to_string() });
    assert_eq!(told(&all), ["> Go", "> [Image #7] Mine"]);
}

#[test]
fn one_without_its_words_is_known_by_its_time() {
    let mut other = user(5_010, "queued", "Mine, as the agent has it");
    other["sentAtMs"] = number(1_000).into();
    let of = [queue("enqueue", 1_000, None), user(0, "typed", "Go")];
    let mut all = read(&of);
    all.sent(&[sent(900, "Mine")]);
    assert_eq!(all.feed(&Line { offset: 90, text: other.to_string() }), [Update::Changed(1)]);
    assert_eq!(told(&all), ["> Go", "> Mine, as the agent has it"]);
}

/// A schedule gave the agent `text`.
fn fires(ms: u64, text: &str) -> [Value; 2] {
    let fire = json!({ "type": "system", "subtype": "scheduled_task_fire", "uuid": format!("f-{ms}"), "timestamp": time(ms), "content": "Resuming the loop" });
    let given = json!({ "type": "user", "uuid": format!("g-{ms}"), "timestamp": time(ms), "isMeta": true, "promptSource": "system", "message": { "role": "user", "content": text } });
    [fire, given]
}

#[test]
fn what_a_schedule_gives_the_agent_is_not_of_the_person() {
    let [fire, given] = fires(3_000, "Look at the build");
    let [again, given_again] = fires(50_000, "Look at the build");
    let of = [
        user(0, "typed", "Go"),
        waits(900, "And the tests"),
        waits(1_000, "Look at the build"),
        says("Hm"),
        queue("dequeue", 3_000, None),
        fire,
        given,
        queue("dequeue", 3_500, None),
        user(3_510, "queued", "And the tests"),
        says("It is red"),
        // The agent rests: nothing waits before it.
        again,
        given_again,
        user(60_000, "typed", "Go on"),
    ];
    let notice = |ms: u64| format!("Scheduled f-{ms}: Resuming the loop | -");
    assert_eq!(told(&read(&of)), ["> Go", "> And the tests", "Hm", &notice(3_000), "It is red", &notice(50_000), "> Go on"]);
    holds_in_pages(&of);
}

/// Each takes one of them out of the queue, whatever lies between in other pages.
#[test]
fn a_schedule_that_waits_twice_with_the_same_words_is_never_of_the_person() {
    let [fire, given] = fires(3_000, "Look");
    let [again, given_again] = fires(4_000, "Look");
    // And once more while the agent rests.
    let [rests, given_then] = fires(50_000, "Look");
    let taken = |ms| queue("dequeue", ms, None);
    let of = [user(0, "typed", "Go"), waits(1_000, "Look"), waits(1_100, "And the tests"), waits(1_200, "Look"), says("Hm"), taken(3_000), fire, given, taken(4_000), again, given_again, taken(5_000), user(5_010, "queued", "And the tests"), says("Done"), rests, given_then];
    let whole = told(&read(&of));
    assert_eq!(whole.iter().filter(|item| item.starts_with(['?', '>'])).collect::<Vec<_>>(), ["> Go", "> And the tests"]);
    holds_in_pages(&of);
    let sorted = |mut told: Vec<String>| {
        told.sort();
        told
    };
    let all = lines(&of);
    for first in 0..=all.len() {
        for second in 0..=first {
            let mut paged = Conversation::new(Agent::Claude);
            all[first..].iter().for_each(|line| drop(paged.feed(line)));
            paged.prepend(&all[second..first]);
            paged.prepend(&all[..second]);
            assert_eq!(sorted(told(&paged)), sorted(whole.clone()), "{second} {first}");
        }
    }
}

/// What schedules gave long ago does not push out what the person took back.
#[test]
fn a_loop_leaves_the_rest_of_the_queue_alone() {
    let mut newer = read(&[queue("popAll", 2_000, Some("one"))]);
    lines(&(0..200).flat_map(|n| fires(3_000 + n, "Look")).collect::<Vec<_>>()).iter().for_each(|line| drop(newer.feed(line)));
    newer.prepend(&lines(&[user(0, "typed", "Go"), waits(1_000, "one")]));
    assert_eq!(told(&newer)[0], "> Go");
    assert!(told(&newer).iter().all(|item| !item.contains("one")));
}

fn reads(name: &str) -> [Value; 2] {
    let [mut call, result] = runs(name);
    call["message"]["content"][0]["name"] = "Read".into();
    call["message"]["content"][0]["input"] = json!({ "file_path": format!("/w/{name}.rs") });
    [call, result]
}

/// Every item with its id, its place and what it reads.
fn exactly(all: &Conversation) -> Vec<String> {
    let note = |item: &Item| if let Item::Step(step) = item { step.note.clone().unwrap_or_default() } else { String::new() };
    all.items().iter().zip(told(all)).map(|(item, told)| format!("{} {told} {}", item.id(), note(item))).collect()
}

#[test]
fn files_read_around_what_was_taken_back_are_one_step() {
    let [a, a_is] = reads("a");
    let [b, b_is] = reads("b");
    let [c, c_is] = reads("c");
    let [d, d_is] = reads("d");
    let back = |text| queue("popAll", 2_000, Some(text));
    let [fire, given] = fires(3_000, "Look");
    let of = [user(0, "typed", "Go"), a, a_is, waits(1_000, "one"), waits(1_100, "two"), b, b_is, back("one"), back("two"), waits(1_200, "Look"), c, fire, given, c_is, d, d_is, says("Done")];
    let whole = read(&of);
    assert_eq!(exactly(&whole), ["u-Go > Go ", "a Read 4 files a.rs, b.rs, c.rs, d.rs", "f-3000 Scheduled f-3000: Resuming the loop | - ", "m-Done Done "]);
    let all = lines(&of);
    for first in 0..=all.len() {
        for second in 0..=first {
            let mut paged = Conversation::new(Agent::Claude);
            all[first..].iter().for_each(|line| drop(paged.feed(line)));
            paged.prepend(&all[second..first]);
            paged.prepend(&all[..second]);
            assert_eq!(exactly(&paged), exactly(&whole), "{second} {first}");
        }
    }
    // Who follows it is told of each that goes.
    let mut live = read(&of[..8]);
    assert_eq!(live.feed(&Line { offset: 80, text: of[8].to_string() }), [Update::Removed(2), Update::Removed(2), Update::Changed(1)]);
    assert_eq!(live.take_joined(), [Joined { id: "b".into(), at: 2, into: "a".into(), next: None }]);
    assert_eq!(live.take_joined(), []);
}

/// What the agent took up stands between them where it was sent, or comes after them: so
/// they are two steps.
#[test]
fn files_read_around_what_was_taken_up_are_two_steps() {
    let [a, a_is] = reads("a");
    let [b, b_is] = reads("b");
    let [remove, taken] = absorbed(5_000, "one");
    holds_in_pages(&[user(0, "typed", "Go"), a.clone(), a_is.clone(), waits(1_000, "one"), b.clone(), b_is.clone(), remove.clone(), taken.clone(), says("Done")]);
    // Also when they lie in three pages.
    let all = lines(&[a, a_is, waits(1_000, "one"), b, b_is, remove, taken]);
    let mut paged = Conversation::new(Agent::Claude);
    all[3..].iter().for_each(|line| drop(paged.feed(line)));
    paged.prepend(&all[2..3]);
    paged.prepend(&all[..2]);
    assert_eq!(told(&paged), ["Read a.rs", "Read b.rs", "> one"]);
}
