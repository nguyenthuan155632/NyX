use super::*;

/// What Codex 0.180 sends, with invented values.
const STATE: &str = include_str!("../../../scripts/fixtures/codex-statusline-state.json");

fn state() -> Value {
    serde_json::from_str(STATE).unwrap()
}

fn plain(tree: &Value) -> String {
    match tree {
        Value::String(text) => text.clone(),
        _ => tree["children"].as_array().unwrap().iter().map(plain).collect(),
    }
}

fn footer(state: &Value) -> String {
    plain(&footer::tree(state, Some("/Users/sam".as_ref())))
}

#[test]
fn a_session_after_a_turn() {
    assert_eq!(footer::segment(&state()), "GPT-6.2 Sol · low fast · ctx 14% · $0.32 · 5h 6% · 7d 21%");
    assert_eq!(footer(&state()), "GPT-6.2 Sol low fast · ~/work/shop · Fix the cart");
}

#[test]
fn before_the_first_turn_there_is_no_use_to_show() {
    let mut state = state();
    state["thread"]["usage"] = json!({"context": {}});
    state["thread"]["name"] = Value::Null;
    assert_eq!(footer::segment(&state), "GPT-6.2 Sol · low fast · 5h 6% · 7d 21%");
    assert_eq!(footer(&state), "GPT-6.2 Sol low fast · ~/work/shop");
    state["account"]["rate_limits"] = json!([]);
    assert_eq!(footer::segment(&state), "GPT-6.2 Sol · low fast");
}

#[test]
fn a_value_of_another_type_leaves_out_only_itself() {
    let mut odd = state();
    odd["thread"]["model"]["service_tier"] = json!("default");
    odd["thread"]["usage"]["context"]["used_tokens"] = json!("many");
    odd["thread"]["usage"]["cost"] = json!(7);
    odd["account"]["rate_limits"][0]["primary_limit"] = Value::Null;
    odd["account"]["rate_limits"][0]["secondary_limit"]["window_minutes"] = json!(90);
    assert_eq!(footer::segment(&odd), "GPT-6.2 Sol · low · ctx 11% · 90m 21%");
    assert_eq!(footer::segment(&Value::Null), "");
    assert_eq!(footer(&Value::Null), "");
}

#[test]
fn small_costs_and_limits_of_other_models() {
    let mut state = state();
    state["thread"]["usage"]["cost"]["total_cost_usd"] = json!(0.001);
    let other = json!({"limit_id": "other", "limit_name": null, "primary_limit": {"used_percent": 99.0, "window_minutes": 60}, "secondary_limit": null});
    state["account"]["rate_limits"].as_array_mut().unwrap().insert(0, other);
    assert_eq!(footer::segment(&state), "GPT-6.2 Sol · low fast · ctx 14% · <$0.01 · 5h 6% · 7d 21%");
}

#[test]
fn the_footer_has_the_items_that_were_chosen() {
    let mut state = state();
    state["config"]["statusline_items"] = json!(["model", "git-branch", "context-remaining", "five-hour-limit", "estimated-thread-cost", "run-state"]);
    assert_eq!(footer(&state), "GPT-6.2 Sol · 89% context left · 5h 6% · $0.32 · ready");
}

#[test]
fn codex_is_answered() {
    let ask = |method: &str, params: Value| answer(&json!({"jsonrpc": "2.0", "id": 3, "method": method, "params": params}).to_string());
    let (reply, _) = ask("initialize", json!({}));
    assert_eq!(reply.unwrap()["result"]["serverInfo"]["name"], "nyx");
    let tool = ask("tools/list", Value::Null).0.unwrap()["result"]["tools"][0].clone();
    assert_eq!(tool["name"], TOOL);
    let entry = tool["_meta"]["openai/ui"]["entrypoints"][0].clone();
    assert_eq!(entry["type"], "statusline");
    let (reply, shown) = ask("resources/read", json!({"uri": entry["resourceUri"], "_meta": {(super::STATE): state()}}));
    let content = reply.unwrap()["result"]["contents"][0].clone();
    assert_eq!(content["mimeType"], "application/json");
    assert_eq!(plain(&serde_json::from_str(content["text"].as_str().unwrap()).unwrap()), "GPT-6.2 Sol low fast · ~/work/shop · Fix the cart".replace('~', "/Users/sam"));
    assert_eq!(shown, Some(state()));
    assert_eq!(ask("resources/read", json!({"uri": "ui://else"})).0.unwrap()["error"]["code"], -32602);
    assert_eq!(ask("server/discover", json!({})).0.unwrap()["error"]["code"], -32601);
    assert_eq!(answer("{").0.unwrap()["error"]["code"], -32700);
    assert_eq!(answer(r#"{"method":"notifications/initialized"}"#), (None, None));
}

#[test]
fn nyx_is_told_that_it_works_only_when_that_changed() {
    let client = Client::stand_in(None);
    let told = |shown: &Shown, at| Told { client: client.clone(), shown: shown.clone(), at };
    let shown = Shown { session_id: "s".into(), works: Some(false), ..Shown::default() };
    assert_eq!(news(None, &shown), Some(shown.clone()));
    assert_eq!(news(Some(&told(&shown, Instant::now())), &shown), None);
    // Again after a while, but not whether it works: a hook knows that better.
    let long_ago = Instant::now().checked_sub(AGAIN).unwrap();
    assert_eq!(news(Some(&told(&shown, long_ago)), &shown), Some(Shown { works: None, ..shown.clone() }));
    let works = Shown { works: Some(true), ..shown.clone() };
    assert_eq!(news(Some(&told(&shown, Instant::now())), &works), Some(works));
    let written = Shown { transcript_path: Some("/t".into()), ..shown.clone() };
    assert_eq!(news(Some(&told(&shown, Instant::now())), &written), Some(Shown { works: None, ..written }));
}

#[test]
fn whether_it_works() {
    let works = |word: &str| works(&json!({"thread": {"agent": {"state": word}}}));
    assert_eq!(["starting", "ready", "working", "thinking", "waiting", "new"].map(works), [None, Some(false), Some(true), Some(true), None, None]);
    assert_eq!(super::works(&Value::Null), None);
}

#[test]
fn nyx_is_told_of_the_limits_when_they_changed() {
    let socket = std::path::PathBuf::from(format!("/tmp/nyx-bar-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let app = std::thread::spawn(move || {
        [(); 2].map(|()| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            std::io::Read::read_to_string(&mut stream, &mut request).unwrap();
            stream.write_all(b"ok\n").unwrap();
            request
        })
    });
    let (mut bar, client) = (Bar::default(), Client::stand_in(Some(("41:7", &socket))));
    let mut state = state();
    let mut tell = |state: &Value| bar.tell_limits("s", of_status(Agent::Codex, state), &client);
    tell(&state);
    tell(&state);
    // One without its windows says nothing, and least of all that nothing is used.
    let full = state["account"]["rate_limits"].take();
    state["account"]["rate_limits"] = json!([{"limit_id": "codex", "primary_limit": null, "secondary_limit": null}]);
    tell(&state);
    state["account"]["rate_limits"] = full;
    state["account"]["rate_limits"][0]["primary_limit"]["used_percent"] = json!(7.2);
    tell(&state);
    let told = |used: u8| format!("nyx 1 agent 41:7 codex shows=77\n{}", json!({"limits": [{"minutes": 300, "used_pct": used, "resets_at": 1_767_240_000}, {"minutes": 10_080, "used_pct": 21, "resets_at": 1_767_800_000}]}));
    assert_eq!(app.join().unwrap(), [told(6), told(7)]);
    std::fs::remove_file(socket).unwrap();
}
