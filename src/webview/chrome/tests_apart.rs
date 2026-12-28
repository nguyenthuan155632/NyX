//! Pages of one Chrome that are apart from its profile and from one another
//! (see `Context`).

use super::more::{beside_in, target};
use super::*;
use crate::webview::accounts;

const CALL: Duration = Duration::from_secs(5);

fn browser(rig: &Rig, method: &str, params: Value) -> Value {
    rig.engine.connection().unwrap().call(None, method, params, CALL).unwrap()
}

/// How many contexts Chrome has beside the profile.
fn contexts(rig: &Rig) -> usize {
    browser(rig, "Target.getBrowserContexts", json!({}))["browserContextIds"].as_array().unwrap().len()
}

/// A session of the test's own with the page of target `target`.
fn attached(rig: &Rig, target: &Value) -> String {
    browser(rig, "Target.attachToTarget", json!({"targetId": target, "flatten": true}))["sessionId"].as_str().unwrap().into()
}

fn evaluate(rig: &Rig, session: &str, script: &str) -> Value {
    let params = json!({"expression": script, "awaitPromise": true, "returnByValue": true});
    rig.engine.connection().unwrap().call(Some(session), "Runtime.evaluate", params, CALL).unwrap()["result"]["value"].clone()
}

/// What Chrome says a page may use.
const MAY: &str = "Promise.all(['camera', 'microphone', 'geolocation', 'notifications', 'midi', 'clipboard-read', 'clipboard-write', 'local-fonts', 'storage-access', 'screen-wake-lock', 'persistent-storage', 'window-management']
    .map((name) => navigator.permissions.query({ name }).then((s) => [name, s.state], () => [name, 'unknown']))).then(Object.fromEntries)";

#[test]
#[ignore = "needs a browser"]
fn pages_of_one_chrome_are_signed_in_as_two_people_at_once() {
    let server = Server::start(accounts::site);
    let mut person = Rig::new();
    let (mut anna, mut ben) = (beside_in(&person, Some(Arc::default())), beside_in(&person, Some(Arc::default())));
    accounts::sign_in(&mut anna, &server, "anna");
    accounts::sign_in(&mut ben, &server, "ben");
    assert_eq!([accounts::account(&mut anna, &server), accounts::account(&mut ben, &server)], ["Signed in as anna", "Signed in as ben"]);
    assert_eq!(accounts::account(&mut person, &server), "Nobody is signed in");

    let kept = accounts::places(&mut anna, &server, Some("anna"));
    assert!(!kept.contains("nothing") && !kept.contains("failed"), "{kept}");
    assert_eq!(accounts::places(&mut anna, &server, None), kept, "it is there the next time");
    assert_eq!(server.times("GET", "/cached.js"), 1, "and so is the file it may keep");
    let bare = accounts::places(&mut ben, &server, None);
    assert!(accounts::is_bare(&bare), "{bare}");
    assert_eq!(server.times("GET", "/cached.js"), 2, "another page asks for it itself");
    assert_eq!(accounts::places(&mut ben, &server, Some("ben")), kept.replace("anna", "ben"));
    assert_eq!(accounts::places(&mut anna, &server, None), kept);
    let bare = accounts::places(&mut person, &server, None);
    assert!(accounts::is_bare(&bare), "{bare}");

    // A name and password in the address open it for this page at most.
    let locked = server.url("/locked").replace("://", "://anna:secret@");
    println!("  with a password in the address: {}", anna.web(&["open", &locked]));
    ben.web(&["open", &server.url("/locked")]);
    has(&ben.web(&["read"]), "Locked");
}

#[test]
#[ignore = "needs a browser"]
fn a_login_is_shared_by_the_pages_of_one_context_and_goes_with_it() {
    let server = Server::start(accounts::site);
    let mut person = Rig::new();
    person.web(&["open", &server.url("/")]);
    let (one, two): (Arc<Context>, Arc<Context>) = Default::default();
    let mut signs_in = beside_in(&person, Some(one.clone()));
    // No file of Chrome's own has this in it.
    let name = "zz7341anna";
    accounts::sign_in(&mut signs_in, &server, name);
    let kept = accounts::places(&mut signs_in, &server, Some(name));
    let (mut pays, mut elsewhere) = (beside_in(&person, Some(one.clone())), beside_in(&person, Some(two)));
    assert_eq!(accounts::account(&mut pays, &server), format!("Signed in as {name}"));
    assert_eq!(accounts::places(&mut pays, &server, None), kept.replace(&format!("session={name}"), "session=nothing"));
    assert_eq!(accounts::account(&mut elsewhere, &server), "Nobody is signed in");
    assert!(accounts::is_bare(&accounts::places(&mut elsewhere, &server, None)));
    assert_eq!(contexts(&person), 2);

    drop((signs_in, pays, elsewhere));
    person.pass(500);
    assert_eq!(contexts(&person), 1, "that of the page that is gone went with it");
    let mut again = beside_in(&person, Some(one));
    assert_eq!(accounts::account(&mut again, &server), format!("Signed in as {name}"), "the other was held on to");
    drop(again);
    person.pass(500);
    assert_eq!(contexts(&person), 0);
    // Nothing of it was written down; what a page of the profile keeps is.
    let folder = person.folder.0.join("chrome");
    let written = |name: &str| std::process::Command::new("/usr/bin/grep").args(["-rlq", name]).arg(&folder).status().unwrap().success();
    assert!(!written(name));
    accounts::places(&mut person, &server, Some("zz7341ben"));
    person.engine.stop();
    assert!(written("zz7341ben") && !written(name));
}

/// A session that asks for nothing is a page of the profile, and an isolated one
/// is not. That the first closes takes nothing of the profile with it.
#[test]
#[ignore = "needs a browser"]
fn a_login_of_the_profile_is_there_for_a_session_and_not_for_an_isolated_one() {
    let server = Server::start(accounts::site);
    let mut person = Rig::new();
    accounts::sign_in(&mut person, &server, "anna");
    let kept = accounts::places(&mut person, &server, Some("anna"));
    let (mut session, mut isolated) = (beside_in(&person, None), beside_in(&person, Some(Arc::default())));
    assert_eq!(accounts::account(&mut session, &server), "Signed in as anna");
    assert_eq!(accounts::places(&mut session, &server, None), kept.replace("session=anna", "session=nothing"));
    assert_eq!(accounts::account(&mut isolated, &server), "Nobody is signed in");
    assert!(accounts::is_bare(&accounts::places(&mut isolated, &server, None)));
    assert_eq!(contexts(&person), 1, "that of the isolated one");

    accounts::sign_in(&mut isolated, &server, "grace");
    assert_eq!(accounts::account(&mut person, &server), "Signed in as anna");
    accounts::sign_in(&mut session, &server, "ben");
    drop((session, isolated));
    person.pass(500);
    assert_eq!(contexts(&person), 0);
    assert_eq!(accounts::account(&mut person, &server), "Signed in as ben");
}

/// Two pages that ask for the same context at once get one.
#[test]
#[ignore = "needs a browser"]
fn pages_that_open_at_once_share_one_context() {
    let server = Server::start(accounts::site);
    let person = Rig::new();
    let context: Arc<Context> = Arc::default();
    let mut all = [(); 4].map(|()| beside_in(&person, Some(context.clone())));
    for rig in &all {
        rig.send(Msg::Load { url: server.url("/account"), made: false });
    }
    for rig in &mut all {
        assert_eq!(rig.until(Duration::from_secs(10), |rig| lock(&rig.tab.state).shown.ends_with("/account").then_some(())), Some(()));
    }
    assert_eq!(contexts(&person), 1);
}

/// What Chrome is told for the profile holds in no context, so each is told
/// anew (see `engine::denies`).
#[test]
#[ignore = "needs a browser"]
fn what_is_denied_in_the_profile_is_denied_in_each_context_by_name() {
    let server = Server::start(accounts::site);
    let mut person = Rig::new();
    let mut rig = beside_in(&person, Some(Arc::default()));
    person.web(&["open", &server.url("/theirs")]);
    rig.web(&["open", &server.url("/shop")]);
    let [profile, session] = ["/theirs", "/shop"].map(|path| attached(&rig, &target(&rig, path).into()));
    let told = evaluate(&rig, &session, MAY);
    assert_eq!(told, evaluate(&rig, &profile, MAY));
    // Pages are told of this one as if they could still ask.
    assert!(told.as_object().unwrap().iter().all(|(name, state)| state == "denied" || (name == "storage-access" && state == "prompt")), "{told}");
    // The profile is still told all of it.
    let own = browser(&rig, "Target.getBrowserContexts", json!({}))["browserContextIds"][0].clone();
    browser(&rig, "Browser.resetPermissions", json!({"browserContextId": own}));
    let untold = evaluate(&rig, &session, MAY);
    println!("  untold: {untold}");
    assert_eq!(untold["clipboard-write"], "granted", "a context needs to be told no more");
    assert_eq!(evaluate(&rig, &profile, MAY), told);
}

/// The process that draws one page is ended.
#[test]
#[ignore = "needs a browser"]
fn a_page_that_crashes_takes_no_other_with_it_and_keeps_its_login() {
    let server = Server::start(accounts::site);
    let person = Rig::new();
    let shared: Arc<Context> = Arc::default();
    let (mut anna, mut pays, mut ben) = (beside_in(&person, Some(shared.clone())), beside_in(&person, Some(shared)), beside_in(&person, Some(Arc::default())));
    accounts::sign_in(&mut anna, &server, "anna");
    accounts::sign_in(&mut ben, &server, "ben");
    assert_eq!(accounts::account(&mut pays, &server), "Signed in as anna");
    pays.web(&["open", &server.url("/pays")]);
    crashes(&anna, "anna");
    anna.pass(1000);
    assert!(matches!(anna.page.view().shown, crate::browsing::Shown::Failed { failure: Failure::Other(why), .. } if why == CRASHED));
    has(&anna.web(&["read"]), CRASHED);
    has(&ben.web(&["read"]), "Signed in as ben");
    assert_eq!(accounts::account(&mut ben, &server), "Signed in as ben");
    // Also not one that has its login.
    has(&pays.web(&["read"]), "Pay");
    assert_eq!(accounts::account(&mut pays, &server), "Signed in as anna");
    starts(&anna.web(&["reload"]), "ok");
    assert_eq!(accounts::account(&mut anna, &server), "Signed in as anna");
}

/// Ends the process of the page that says `who` is signed in.
fn crashes(rig: &Rig, who: &str) {
    let all = browser(rig, "Target.getTargets", json!({}));
    let mut pages = all["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == "page").map(|t| attached(rig, &t["targetId"]));
    let session = pages.find(|session| evaluate(rig, session, "document.body.innerText").as_str().is_some_and(|text| text.contains(who))).unwrap();
    let _ = rig.engine.connection().unwrap().send(Some(&session), "Page.crash", json!({}));
}

/// What the person takes over, and what a page asks them then, is of one page.
#[test]
#[ignore = "needs a browser"]
fn a_page_that_is_taken_over_or_asks_holds_no_other_up() {
    let server = Server::start(accounts::site);
    let mut anna = Rig::alone();
    let mut ben = beside_in(&anna, Some(Arc::default()));
    accounts::sign_in(&mut ben, &server, "ben");
    anna.web(&["open", &server.url("/pays")]);
    let effects = anna.page.take_over(Instant::now());
    anna.effects(effects);
    starts(&anna.web(&["read"]), "paused");
    has(&ben.web(&["read"]), "Signed in as ben");
    anna.send(Msg::Eval { tag: 1, script: "document.querySelector('button').click(); ''".into(), gesture: true });
    let (id, says) = anna.until(Duration::from_secs(3), |rig| rig.dialogs.pop()).unwrap();
    assert_eq!(says, "Pay now?");
    assert_eq!(accounts::account(&mut ben, &server), "Signed in as ben");
    anna.send(Msg::DialogAnswer { id, answer: Answer::Ok });
    anna.pass(300);
    let effects = anna.page.hand_back(Instant::now());
    anna.effects(effects);
    starts(&anna.web(&["wait"]), "resumed");
    has(&anna.web(&["read"]), "Paid");
}

/// All of Chrome ends: that every page has in common, and what was in memory
/// only is gone.
#[test]
#[ignore = "needs a browser"]
fn when_chrome_itself_ends_the_logins_apart_are_gone_and_it_is_said() {
    let server = Server::start(accounts::site);
    let mut anna = Rig::alone();
    accounts::sign_in(&mut anna, &server, "anna");
    let pid = anna.engine.pid().unwrap() as i32;
    // SAFETY: the Chrome this test started.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    anna.pass(1500);
    has(&anna.web(&["read"]), STOPPED_APART);
    starts(&anna.web(&["reload"]), "ok");
    assert_eq!(accounts::account(&mut anna, &server), "Nobody is signed in");
    assert_eq!(contexts(&anna), 1, "it is apart in the new one too");
    assert_eq!(anna.engine.keeps_apart(), Ok(()), "a Chrome that went says nothing of the next");
}
