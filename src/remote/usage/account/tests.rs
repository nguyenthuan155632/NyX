use std::cell::RefCell;
use std::path::PathBuf;

use serde_json::json;

use super::*;

const NOW: u64 = 1_798_860_000;
/// Nothing that a person has.
const TOKEN: &str = "made-up-token-7f3a";
const ACCOUNT: &str = "made-up-account-91";

/// With the keys of the real answer, and invented values.
fn of_anthropic() -> Value {
    json!({
        "five_hour": {"utilization": 13.0, "utilization_precise": 12.4, "resets_at": "2027-01-02T05:00:00.123456+00:00"},
        "seven_day": {"utilization": 42.0, "utilization_precise": 41.4, "resets_at": "2027-01-07T00:00:00+00:00"},
        "seven_day_opus": null, "seven_day_sonnet": null, "extra_usage": {"is_enabled": false, "utilization": null},
        "limits": [
            {"kind": "session", "group": "session", "percent": 13, "percent_precise": 12.4, "resets_at": "2027-01-02T05:00:00+00:00", "scope": null},
            {"kind": "weekly_all", "group": "weekly", "percent": 42, "percent_precise": 41.4, "resets_at": "2027-01-07T00:00:00+00:00", "scope": null},
            {"kind": "weekly_scoped", "group": "weekly", "percent": 67, "percent_precise": 66.6, "resets_at": "2027-01-07T00:00:00+00:00", "scope": {"model": {"id": null, "display_name": "Opus"}, "surface": null}},
            {"kind": "weekly_scoped", "group": "weekly", "percent": 9, "resets_at": null, "scope": {"model": null, "surface": "x"}}
        ]
    })
}

fn of_openai() -> Value {
    json!({
        "user_id": "made-up-user", "account_id": ACCOUNT, "email": "sam@example.com", "plan_type": "plus",
        "rate_limit": {"allowed": true, "limit_reached": false,
            "primary_window": {"used_percent": 23, "limit_window_seconds": 18000, "reset_after_seconds": 6000, "reset_at": 1_798_866_000u64},
            "secondary_window": {"used_percent": 8, "limit_window_seconds": 604_800, "reset_after_seconds": 420_000, "reset_at": 1_799_280_000u64}},
        "additional_rate_limits": null, "credits": {"has_credits": false, "balance": "0"}
    })
}

fn window(minutes: u32, used_pct: u8, resets_at: u64, label: Option<&str>) -> Window {
    Window { minutes, used_pct, resets_at: Some(resets_at), label: label.map(Into::into) }
}

/// What is run, and with what.
type Ran = (&'static str, Vec<&'static str>, String);

/// A Mac whose keychain and vendor say this.
struct Mac {
    keychain: Option<(i32, String)>,
    vendor: Option<(i32, String)>,
    ran: RefCell<Vec<Ran>>,
}

impl Mac {
    fn new(login: &Value, answer: &Value) -> Self {
        Self { keychain: Some((0, format!("{login}\n"))), vendor: Some((0, format!("{answer}\n200 "))), ran: RefCell::default() }
    }

    fn vendor(self, code: i32, text: &str) -> Self {
        Self { vendor: Some((code, text.into())), ..self }
    }

    fn run(&self, call: Call) -> Result<Said, Unsaid> {
        let says = if call.program.ends_with("security") { &self.keychain } else { &self.vendor };
        self.ran.borrow_mut().push((call.program, call.args, call.input.unwrap_or_default()));
        says.clone().map(|(code, text)| Said { code: Some(code), text }).ok_or(Unsaid::Failed)
    }

    fn claude(&self) -> Result<Reading, No> {
        claude(&|call| self.run(call), NOW)
    }
}

fn login() -> Value {
    json!({"mcpOAuth": {}, "claudeAiOauth": {"accessToken": TOKEN, "refreshToken": "made-up-other", "expiresAt": (NOW + 60) * 1000, "subscriptionType": "max", "organizationUuid": "made-up-org"}})
}

/// The folder of Codex, with this login.
struct Home(PathBuf);

impl Home {
    fn new(name: &str, login: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nyx-usage-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("auth.json"), login).unwrap();
        Self(path)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn codex_login() -> String {
    json!({"auth_mode": "chatgpt", "OPENAI_API_KEY": null, "tokens": {"id_token": "made-up-id", "access_token": TOKEN, "refresh_token": "made-up-other", "account_id": ACCOUNT}}).to_string()
}

#[test]
fn anthropic_is_asked_with_the_login_of_claude_code() {
    let mac = Mac::new(&login(), &of_anthropic());
    let windows = vec![window(300, 12, 1_798_866_000, None), window(10_080, 41, 1_799_280_000, None), window(10_080, 66, 1_799_280_000, Some("Opus"))];
    assert_eq!(mac.claude(), Ok(Reading { windows, plan: Some("max".into()) }));
    let ran = mac.ran.borrow();
    assert_eq!((ran[0].0, &*ran[0].1, &*ran[0].2), ("/usr/bin/security", &["find-generic-password", "-s", "Claude Code-credentials", "-w"][..], ""));
    let (program, args, input) = &ran[1];
    assert_eq!((*program, args[0], args[args.len() - 2], args[args.len() - 1]), ("/usr/bin/curl", "--disable", "--url", "https://api.anthropic.com/api/oauth/usage"));
    assert_eq!(input.lines().filter(|line| line.contains(TOKEN)).collect::<Vec<_>>(), [format!("header = \"Authorization: Bearer {TOKEN}\"")]);
    assert!(input.contains("header = \"anthropic-beta: oauth-2025-04-20\"\n"));
}

#[test]
fn openai_is_asked_with_the_login_of_codex() {
    let (mac, home) = (Mac::new(&Value::Null, &of_openai()), Home::new("asks", &codex_login()));
    let windows = vec![window(300, 23, 1_798_866_000, None), window(10_080, 8, 1_799_280_000, None)];
    assert_eq!(codex(&|call| mac.run(call), &home.0), Ok(Reading { windows, plan: Some("plus".into()) }));
    let ran = mac.ran.borrow();
    assert_eq!((ran.len(), ran[0].1.last()), (1, Some(&"https://chatgpt.com/backend-api/wham/usage")));
    assert!(ran[0].2.contains(&format!("header = \"chatgpt-account-id: {ACCOUNT}\"\n")));
}

/// Anybody on the Mac can see the words that a program is started with.
#[test]
fn a_login_is_only_in_the_input_and_goes_nowhere_else() {
    let (mac, home) = (Mac::new(&login(), &of_anthropic()), Home::new("words", &codex_login()));
    mac.claude().unwrap();
    let _ = codex(&|call| mac.run(call), &home.0);
    let secret = |text: &str| text.contains("made-up");
    for (program, args, input) in mac.ran.borrow().iter() {
        assert!(!args.iter().any(|arg| secret(arg)), "{args:?}");
        if program.ends_with("curl") {
            let after = |name: &str| args.iter().position(|arg| *arg == name).map(|at| args[at + 1]);
            assert_eq!((after("--proto"), after("--max-redirs"), after("--max-time")), (Some("=https"), Some("0"), Some("10")));
            assert!(!args.iter().any(|arg| ["--location", "-L", "--verbose", "-v"].contains(arg)));
            assert!(!input.contains("url") && !input.contains("made-up-other") && !input.contains("made-up-org"), "only what it needs");
        }
    }
}

#[test]
fn nothing_that_is_told_has_a_login_in_it() {
    let token = Secret::new(TOKEN).unwrap();
    assert_eq!(format!("{token:?} {:?}", Some(&token)), "Secret Some(Secret)");
    // A vendor that says all it was told.
    let echo = format!("{{\"error\":\"{TOKEN} {ACCOUNT}\"}}\n");
    let home = Home::new("echo", &codex_login());
    for (code, status) in [(0, "200 "), (0, "401 "), (0, "403 "), (0, "429 7"), (0, "302 "), (0, "500 "), (0, TOKEN), (6, "000 ")] {
        let mac = Mac::new(&login(), &Value::Null).vendor(code, &format!("{echo}{status}"));
        for (agent, no) in [(Agent::Claude, mac.claude()), (Agent::Codex, codex(&|call| mac.run(call), &home.0))] {
            let no = no.unwrap_err();
            let told = format!("{no:?} {}", no.words(agent));
            assert!(!told.contains("made-up"), "{told}");
        }
    }
    let told = format!("{:?}", codex(&|call| Mac::new(&Value::Null, &of_openai()).run(call), &home.0).unwrap());
    assert!(!told.contains("made-up") && !told.contains('@'), "{told}");
}

#[test]
fn why_there_is_nothing_is_said() {
    let with = |change: &dyn Fn(&mut Mac)| {
        let mut mac = Mac::new(&login(), &of_anthropic());
        change(&mut mac);
        (mac.claude().unwrap_err(), mac.ran.borrow().len())
    };
    // Without a login that can be good nobody is asked.
    assert_eq!(with(&|mac| mac.keychain = Some((44, String::new()))), (No::SignedOut, 1));
    assert_eq!(with(&|mac| mac.keychain = Some((128, String::new()))), (No::Shut, 1), "the person said no");
    assert_eq!(with(&|mac| mac.keychain = None), (No::Shut, 1), "nobody answered");
    for other in ["", "nonsense", "{\"mcpOAuth\":{}}", "{\"claudeAiOauth\":{\"accessToken\":\"a\\nb\"}}", "{\"claudeAiOauth\":{\"accessToken\":\"a\\\"b\"}}"] {
        assert_eq!(with(&|mac| mac.keychain = Some((0, other.into()))), (No::SignedOut, 1), "{other}");
    }
    let mut over = login();
    over["claudeAiOauth"]["expiresAt"] = json!(NOW * 1000);
    assert_eq!(with(&|mac| mac.keychain = Some((0, over.to_string()))), (No::Over, 1));
    let answers = [("{}\n401 ", No::Refused), ("\n429 1200", No::Often(Some(1200))), ("\n429 ", No::Often(None)), ("\n302 ", No::Unclear), ("<html>\n200 ", No::Unclear), ("{}\n200 ", No::Unclear), ("", No::Unclear)];
    for (answer, no) in answers {
        assert_eq!(with(&|mac| mac.vendor = Some((0, answer.into()))), (no, 2), "{answer}");
    }
    assert_eq!(with(&|mac| mac.vendor = Some((28, "\n000 ".into()))), (No::Unreachable, 2));
    assert_eq!(with(&|mac| mac.vendor = None), (No::Unreachable, 2));
}

#[test]
fn what_is_given_up_is_no_refusal() {
    for asked in ["security", "curl"] {
        let mac = Mac::new(&login(), &of_anthropic());
        let run = |call: Call| if call.program.ends_with(asked) { Err(Unsaid::Gone) } else { mac.run(call) };
        assert_eq!(claude(&run, NOW), Err(No::Gone), "{asked}");
    }
    assert_eq!(codex(&|_| Err(Unsaid::Gone), &Home::new("left", &codex_login()).0), Err(No::Gone));
}

#[test]
fn a_codex_without_such_a_login_asks_nobody() {
    let asked = |home: &Path| codex(&|_| panic!("somebody was asked"), home).unwrap_err();
    assert_eq!(asked(Path::new("/nonexistent")), No::SignedOut);
    assert_eq!(asked(&Home::new("key", r#"{"auth_mode":"apikey","OPENAI_API_KEY":"made-up","tokens":null}"#).0), No::SignedOut);
    assert_eq!(asked(&Home::new("odd", "nonsense").0), No::Shut);
}

#[test]
fn a_keychain_that_answers_in_hex_is_read() {
    let hex: String = login().to_string().replace("max", "mäx").bytes().map(|b| format!("{b:02x}")).collect();
    let mac = Mac { keychain: Some((0, hex)), ..Mac::new(&Value::Null, &of_anthropic()) };
    assert_eq!(mac.claude().map(|reading| (reading.windows.len(), reading.plan)), Ok((3, None)));
}

#[test]
fn the_answers_of_before_and_odd_ones_are_read() {
    let sonnet = json!({"five_hour": null, "seven_day": {"utilization": 5.0, "resets_at": null}, "seven_day_sonnet": {"utilization": 7, "resets_at": "2027-01-07T00:00:00Z"}});
    assert_eq!(answers::claude(&sonnet).unwrap(), [Window { resets_at: None, ..window(10_080, 5, 1, None) }, window(10_080, 7, 1_799_280_000, Some("Sonnet"))]);
    // Only the list, with a time in seconds, and one that stands for nothing.
    let list = json!({"limits": [{"kind": "session", "percent": 0, "resets_at": null}, {"kind": "weekly_all", "percent": 5, "resets_at": 1_799_280_000u64}]});
    assert_eq!(answers::claude(&list).unwrap(), [window(10_080, 5, 1_799_280_000, None)]);
    let mut openai = of_openai();
    openai["rate_limit"] = Value::Null;
    openai["plan_type"] = json!("<b>plus</b>");
    openai["additional_rate_limits"] = json!([{"limit_name": "Luna", "metered_feature": "x", "rate_limit": {"primary_window": {"used_percent": 101, "limit_window_seconds": 3601, "reset_at": 9}}}]);
    assert_eq!(answers::codex(&openai), Some((None, vec![window(61, 100, 9, Some("Luna"))])));
    assert_eq!((answers::claude(&json!({"error": {}})), answers::claude(&json!([]))), (None, None));
    assert_eq!(answers::codex(&json!({"detail": "x"})), None);
}

#[test]
fn a_program_that_takes_too_long_is_stopped() {
    let call = |args: &[&'static str], input: Option<&str>, limit| Call { program: "/bin/sh", args: args.to_vec(), input: input.map(Into::into), limit: Duration::from_millis(limit) };
    let said = run(call(&["-c", "cat; echo \"${HOME-none}\"; exit 3"], Some("hi "), 5000), &|| false).unwrap();
    assert_eq!((said.code, &*said.text), (Some(3), "hi none\n"), "it has nothing of our environment");
    let began = std::time::Instant::now();
    assert_eq!(run(call(&["-c", "exec sleep 20"], None, 100), &|| false).err(), Some(Unsaid::Failed));
    let leaves = || began.elapsed() > Duration::from_millis(300);
    assert_eq!(run(call(&["-c", "exec sleep 20"], None, 20_000), &leaves).err(), Some(Unsaid::Gone), "nobody waits for it");
    let missing = Call { program: "/nonexistent", ..call(&[], None, 100) };
    assert_eq!(run(missing, &|| false).err(), Some(Unsaid::Failed));
    assert!(began.elapsed() < Duration::from_secs(5));
}

/// Asks both vendors with the logins on this Mac, and says only how much is used.
#[test]
#[ignore = "asks Anthropic and OpenAI"]
fn the_vendors_answer() {
    for agent in [Agent::Claude, Agent::Codex] {
        let windows = ask(agent, &|| false).map(|reading| reading.windows);
        println!("{}: {windows:?}", agent.program());
        assert!(windows.is_ok_and(|windows| !windows.is_empty()));
    }
}
