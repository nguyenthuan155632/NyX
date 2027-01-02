use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};

use super::*;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(|word| word.replace('+', " ")).collect()
}

fn sends(line: &str) -> (Way, Value) {
    match meant(&words(line), None, Path::new("/")).unwrap() {
        Meant::Send { way, body, .. } => (way, body),
        other => panic!("{line}: {other:?}"),
    }
}

fn refuses(line: &str) -> Refusal {
    meant(&words(line), None, Path::new("/")).expect_err(line)
}

#[test]
fn how_it_goes_in_and_out_is_no_word_of_the_message() {
    let of = |line: &str| Command::of(&line.split(' ').collect::<Vec<_>>());
    let command = |words: &[&str], json, stdin| Command { words: words.iter().map(|word| (*word).to_string()).collect(), json, stdin };
    assert_eq!(of("propose --json -"), command(&["propose"], None, true));
    assert_eq!(of("propose --json - --json"), command(&["propose"], Some(true), true));
    assert_eq!(of("status --text"), command(&["status"], Some(false), false));
    assert_eq!(of("status --text --json"), command(&["status"], Some(true), false));
    assert_eq!(of("raise --title x --text y"), command(&["raise", "--title", "x", "--text", "y"], None, false), "there it is a field");
}

#[test]
fn what_an_agent_says_is_checked_before_it_is_sent() {
    let (way, body) = sends("stand d3@2#9f2c41 agree --because e2");
    assert_eq!((way, &body["verb"], &body["args"]), (Way::Command, &json!("stand"), &json!(["d3@2#9f2c41", "agree"])));
    let refusal = refuses("status now please");
    assert_eq!((refusal.code, refusal.say.contains("nyx council status")), (Code::WrongUse, true));
    assert!(refuses("vote d3").say.contains("`stand`"));
    // What only the person does, and has no command yet, is told so too.
    assert_eq!(refuses("land").code, Code::NeedsPerson);
}

#[test]
fn what_only_looks_names_the_thing_or_the_council() {
    assert_eq!(sends("read d3").1, json!({ "verb": "read", "id": "d3" }));
    assert_eq!(sends("log --from 7 --council cn_1").1, json!({ "verb": "log", "from": "7", "council": "cn_1" }));
    assert_eq!(sends("status cn_1").1["council"], "cn_1");
    let Meant::Send { body, to, .. } = meant(&words("export --to out.md --names"), None, Path::new("/")).unwrap() else { panic!() };
    assert_eq!((body, to), (json!({ "verb": "export", "names": true }), Some("out.md".into())));
    for bad in ["read d3 d4", "list all", "export --too x", "log --from"] {
        let refusal = refuses(bad);
        assert!(refusal.code == Code::WrongUse && refusal.say.contains("Write it as: nyx council"), "{bad}: {}", refusal.say);
    }
}

#[test]
fn a_start_says_who_takes_part_and_nothing_that_was_not_asked_for() {
    let (way, body) = sends("new Which+way+to+sync --seat 7 --seat codex");
    assert_eq!((way, body), (Way::Person, json!({ "do": "new", "objective": "Which way to sync", "seats": [{ "pane": 7 }, { "agent": "codex" }], "folder": "/" })));
    let (_, body) = sends("new x --seat claude,codex --wakes --commits --together --mode build --turns=3 --folder /usr");
    assert_eq!((&body["wakes"], &body["commits"], &body["alone"], &body["mode"], &body["turns"], &body["folder"]), (&json!(true), &json!(true), &json!(false), &json!("build"), &json!(3), &json!("/usr")));
    assert_eq!(sends("new x --wakes 5 --seat 7 --seat 8").1["wakes"], 5);
    for bad in ["new", "new x", "new x --seat 7", "new x --seat 7 --seat gemini", "new x y --seat 7 --seat 8", "new x --seat 7 --seat 8 --folder /no/such", "new x --seat 7 --seat 8 --alone --together", "new x --seat 7 --seat 8 --land"] {
        assert!(refuses(bad).say.contains("nyx council new"), "{bad}");
    }
}

#[test]
fn what_the_person_decides_goes_its_own_way() {
    assert_eq!(sends("rule d3@2#9f2c41 yes --why it+holds"), (Way::Person, json!({ "do": "rule", "why": "it holds", "decision": "d3@2#9f2c41", "say": "yes" })));
    assert_eq!(sends("approve 9f --without t2 --without t3").1, json!({ "do": "approve", "without": ["t2", "t3"], "plan": "9f" }));
    assert_eq!(sends("wakes off --seats a,b").1, json!({ "do": "wakes", "seats": ["a", "b"], "say": "off" }));
    assert_eq!(sends("close --anyway --council cn_1").1, json!({ "do": "close", "anyway": true, "council": "cn_1" }));
    for bad in ["approve", "rule d3", "pause now", "pause --pause", "close --anyway=yes", "invite b --pane x", "wakes on --limit", "pause --council a --council b"] {
        assert_eq!(refuses(bad).code, Code::WrongUse, "{bad}");
    }
}

#[test]
fn help_needs_no_nyx() {
    for (line, has) in [("help", "join CODE"), ("help stand", "signs one wording"), ("stand --help", "signs one wording"), ("help person", "approve PLAN"), ("approve --help", "no other"), ("help wake", "asks"), ("help export", "nyx council export"), ("-h", "join CODE")] {
        let Ok(Meant::Help(about)) = meant(&words(line), None, Path::new("/")) else { panic!("{line}") };
        let text = text::of(&help(about.as_deref()).unwrap());
        assert!(text.contains(has) || has == "asks" && text.contains("hook of Claude Code"), "{line}: {text}");
    }
    assert_eq!(meant(&[], None, Path::new("/")), Ok(Meant::Help(None)));
    assert!(help(Some("nonsense")).is_err());
}

#[test]
fn the_status_says_how_it_went() {
    let of = |answer: Value| show(&answer, true);
    assert_eq!(of(json!({ "ok": true })), DONE);
    assert_eq!(of(Refusal::new(Code::WrongUse, "x").json()), WRONG_USE);
    assert_eq!(of(Refusal::new(Code::Busy, "x").json()), NO_ANSWER);
    assert_eq!(of(json!({ "ok": false, "pending": true })), NO_ANSWER);
    assert_eq!(of(Refusal::new(Code::NeedsPerson, "x").json()), REFUSED);
}

/// An app that answers so, one after the other. What it was sent comes back.
fn app(name: &str, answers: Vec<String>) -> (PathBuf, Arc<Mutex<Vec<Value>>>) {
    let socket = PathBuf::from(format!("/tmp/nyx-council-cli-{}-{name}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (heard, path) = (Arc::clone(&asked), socket.clone());
    std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = vec![0; 64 * 1024];
            let n = stream.read(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes[..n]).into_owned();
            heard.lock().unwrap().push(serde_json::from_str(text.split_once('\n').unwrap().1).unwrap());
            let _ = stream.write_all(answer.as_bytes());
        }
        let _ = std::fs::remove_file(path);
    });
    (socket, asked)
}

#[test]
fn what_is_not_written_yet_is_asked_for_again_with_the_same_op() {
    let pending = "ok\n{\"ok\":false,\"pending\":true,\"retry\":true}".to_string();
    let busy = format!("ok\n{}", Refusal::new(Code::Busy, "x").json());
    let (socket, asked) = app("again", vec![pending, busy, "ok\n{\"ok\":true,\"seq\":4}".into()]);
    let to = To { socket: Some(socket), pane: Some("1:2".into()), said: Said::default() };
    assert_eq!(ask(&to, Way::Command, json!({ "verb": "leave" })).unwrap()["seq"], 4);
    let ops: Vec<Value> = asked.lock().unwrap().iter().map(|body| body["op"].clone()).collect();
    assert!(ops.len() == 3 && ops.iter().all(|op| *op == ops[0] && op.as_str().unwrap().len() == 35), "{ops:?}");
    assert!(nyx_council::OpId::from(ops[0].as_str().unwrap()).is_form());
    assert_ne!(asking::new_op(), asking::new_op());
}

#[test]
fn an_app_that_is_gone_or_quits_is_no_answer() {
    let to = |socket: Option<PathBuf>| To { socket, pane: Some("1:2".into()), said: Said::default() };
    assert!(ask(&to(None), Way::Command, json!({})).unwrap_err().contains("only in a pane of NyX"));
    assert!(ask(&to(Some("/tmp/nyx-no-such.sock".into())), Way::Command, json!({})).unwrap_err().contains("not running"));
    let (socket, _) = app("quits", vec!["error NyX is quitting\n".into()]);
    assert!(ask(&to(Some(socket)), Way::Command, json!({ "op": "op_mine" })).unwrap_err().contains("`--op op_mine`"));
}

#[test]
fn an_export_goes_to_a_new_file_only() {
    let folder = PathBuf::from(format!("/tmp/nyx-council-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder).unwrap();
    let answer = json!({ "ok": true, "council": "cn_1", "name": "which-way.md", "text": "# Which way\n" });
    assert_eq!(export(&answer, None, &folder, true), DONE);
    assert_eq!(std::fs::read_to_string(folder.join("which-way.md")).unwrap(), "# Which way\n");
    assert_eq!(export(&answer, None, &folder, true), FILE, "it is there");
    assert_eq!(export(&answer, Some(Path::new("no/such/x.md")), &folder, true), FILE);
    let bad = json!({ "ok": true, "name": "../out.md", "text": "x" });
    assert_eq!(export(&bad, None, &folder, true), DONE);
    assert!(folder.join("council.md").is_file());
    std::fs::remove_dir_all(folder).unwrap();
}
