//! That the pages of sessions are nobody else's (see `swarm`): real panes with
//! real pages, held as in `teardown_tests`.

use super::swarm::roomiest;
use super::teardown_tests::Held;
use super::*;
use crate::swarm::{Outcome, Plan, RunId, Scenario, SessionId, Setup, Storage};
use browsing::{Command, Driver, Engine, Page, Profile};

const HAND: &str = "error  session closed: s_login has ended as cancelled (its page was closed)";

/// A terminal with a page of its own, a run, and two sessions with a page each.
struct Tests {
    held: Held,
    terminal: u64,
    own: u64,
    run: RunId,
    login: u64,
    search: u64,
}

fn tests() -> Tests {
    let mut held = Held::new();
    let terminal = held.terminal();
    let own = held.page(Profile::Agent, Some(terminal));
    let run = starts(&mut held, terminal, 2);
    let [login, search] = ["login", "search"].map(|name| adds(&mut held, run, name, Setup::default()));
    Tests { held, terminal, own, run, login, search }
}

fn starts(held: &mut Held, terminal: u64, jobs: usize) -> RunId {
    held.swarm.start(terminal, "suite", Plan { jobs, ..Plan::default() }, held.now).unwrap().0
}

/// The page of a new session, which has a slot.
pub(super) fn adds(held: &mut Held, run: RunId, name: &str, setup: Setup) -> u64 {
    let (member, _) = held.swarm.create(run, name, (setup, Scenario::default()), Ok(()), held.now).unwrap();
    held.swarm.asks(member.session, held.now);
    held.session_page(member)
}

fn session(held: &Held, run: RunId, name: &str) -> SessionId {
    held.swarm.task(run, name).unwrap().session
}

fn pending<const N: usize>(tickets: [u64; N]) -> [String; N] {
    tickets.map(|t| format!("pending {t}"))
}

#[test]
fn a_command_without_a_session_never_finds_the_page_of_one() {
    let Tests { mut held, terminal, own, login, search, .. } = tests();
    assert_eq!(own_page(&held.panes, terminal), Some(own));
    // Its own page is gone: it has none, and takes on none of those, though no
    // terminal owns them and they may well be in its tab.
    let _ = held.close(&[own]);
    assert_eq!(own_page(&held.panes, terminal), None);
    let left = held.page(Profile::Agent, None);
    assert_eq!(page_to_adopt(&held.panes, &[terminal, login, search], Engine::WebKit), None);
    assert_eq!(page_to_adopt(&held.panes, &[terminal, login, search, left], Engine::WebKit), Some(left));
    assert_eq!(page_to_adopt(&held.panes, &[left], Engine::Chrome), None);
    // Nor should one ever have an owner.
    held.web(login).owner = Some(terminal);
    assert_eq!(own_page(&held.panes, terminal), None);
}

#[test]
fn a_session_whose_page_is_closed_by_hand_is_closed_and_the_rest_goes_on() {
    let Tests { mut held, own, run, login, search, .. } = tests();
    let (waits, others, owns) = (held.busy(login), held.busy(search), held.busy(own));
    let session = session(&held, run, "login");

    let left = held.close(&[login]);
    assert_eq!(held.said(waits), [HAND; 3]);
    assert!(left.pages.is_empty());
    assert_eq!(format!("error  {}", held.swarm.live(session).unwrap_err()), HAND);
    // Late, from its view.
    held.answers(waits.map(|ticket| browsing::Effect::Reply { ticket, text: "ok".into() }).into());
    assert_eq!(held.said(waits), [HAND; 3]);

    assert_eq!((held.said(others), held.said(owns)), (pending(others), pending(owns)));
    assert!(held.swarm.task(run, "search").is_ok());
    assert!(matches!(held.web(search).page.view().driver, Driver::Agent(_)));
}

/// As `App::close_runs_of` does it, before the terminal goes itself.
#[test]
fn the_sessions_of_a_terminal_close_with_it_and_those_of_another_do_not() {
    let Tests { mut held, terminal, own, run, login, search } = tests();
    let other = held.terminal();
    let theirs = starts(&mut held, other, 2);
    let stays = adds(&mut held, theirs, "login", Setup::default());
    let (waits, goes_on) = (held.busy(login), held.busy(stays));

    assert_eq!(held.swarm.runs_of(&[terminal]), [run]);
    let now = held.now;
    let (tasks, _) = held.teardown().close_run(run, "its run was closed", now);
    assert_eq!(tasks, 2);
    let (mut pages, stay) = held.swarm.ended_pages();
    pages.sort();
    assert_eq!((&pages[..], stay), (&[login, search][..], vec![]));
    let left = held.close(&pages);
    assert!(left.pages.is_empty(), "none is left to the person");
    assert!(held.said(waits).iter().all(|said| said.starts_with("cancelled  ")), "{:?}", held.said(waits));
    let [(at, _)] = &held.close(&[terminal]).pages[..] else { panic!("its own page is left") };
    assert_eq!(*at, own);
    assert_eq!(held.swarm.task(run, "login").unwrap_err(), "run closed: run_1 and its sessions take no more commands");
    assert_eq!(held.said(goes_on), pending(goes_on));
    assert!(held.swarm.task(theirs, "login").is_ok());
}

#[test]
fn cancelling_one_session_answers_its_commands_and_no_others() {
    let Tests { mut held, own, login, search, .. } = tests();
    let (others, waits, owns) = (held.busy(search), held.busy(login), held.busy(own));
    let now = held.now;
    let session = held.web(login).session.as_ref().unwrap().session;
    assert_eq!(held.teardown().cancel_commands(session, now).0, 3);
    let said = held.said(waits);
    assert!(said.iter().all(|s| s.starts_with("cancelled  ")), "{said:?}");
    assert_eq!((held.said(others), held.said(owns)), (pending(others), pending(owns)));
    // It has its page still.
    let next = held.command(login, Command::Open("https://docs.nyx.test/".into()));
    assert_eq!(held.said([next]), pending([next]));
}

/// Each has a prompt with the same number, and commands that wait.
#[test]
fn what_the_person_answers_or_takes_over_is_told_in_one_session_only() {
    let Tests { mut held, own, login, search, .. } = tests();
    let (waits, others, owns) = (held.busy(login), held.busy(search), held.busy(own));
    let seen = held.now;
    held.web(login).page.seen(1, seen);
    let effects = held.web(login).page.answer(browsing::Answer::Deny, 1, seen + Duration::from_secs(1));
    held.answers(effects);
    let [_, _, asked] = held.said(waits);
    assert!(asked.starts_with("denied"), "{asked}");
    assert_eq!((held.said(others), held.said(owns)), (pending(others), pending(owns)));

    let effects = held.web(search).page.take_over(seen + Duration::from_secs(2));
    held.answers(effects);
    let [opens, reads, _] = held.said(others);
    assert!(opens.starts_with("paused") && reads.starts_with("paused"), "{opens}, {reads}");
    assert!(matches!(held.web(search).page.view().driver, Driver::Paused(_)));
    for page in [login, own] {
        assert!(matches!(held.web(page).page.view().driver, Driver::Agent(_)));
    }
    assert_eq!(held.said(owns), pending(owns));
}

#[test]
fn nothing_of_a_session_is_kept_or_shared() {
    let Tests { mut held, own, login, search, .. } = tests();
    assert!(held.web(own).kept() && !held.web(login).kept());
    assert!(held.web(login).keeps.state.is_empty(), "its history has no file");
    assert!(!held.web(login).private(), "the rules for agents are its own");
    let mut tree = Tree::new(login);
    tree.split(login, search, Split::Right);
    let left_out = |id: u64| held.panes[&id].web.as_ref().is_some_and(|w| !w.kept());
    assert!(session::saved_panes(&tree, login, left_out).is_none(), "its tab is not saved");
    // Nor is the person's zoom what is tested, or what they let a site show.
    let mut sites = sitesettings::Sites::default();
    sites.set_zoom("docs.nyx.test", 1.5);
    sites.set_ads_off("docs.nyx.test", true);
    assert!(held.web(own).ads_off(&sites, "docs.nyx.test") && !held.web(login).ads_off(&sites, "docs.nyx.test"));
    assert_eq!((held.web(own).zoom_of(&sites, "docs.nyx.test"), held.web(login).zoom_of(&sites, "docs.nyx.test")), (1.5, 1.0));
}

/// With an isolated page it is as with one that has the profile's logins.
#[test]
fn nothing_of_an_isolated_session_is_kept_either() {
    let Tests { mut held, run, .. } = tests();
    let page = adds(&mut held, run, "apart", Setup { storage: Storage::Isolated, ..Setup::default() });
    assert!(!held.web(page).kept() && held.web(page).keeps.state.is_empty());
}

/// Whose cookies and logins the page has; `None` for those of a profile.
fn place(held: &mut Held, page: u64, shared: bool) -> Option<webview::Apart> {
    match held.web(page).store(shared) {
        webview::Store::Apart(apart) => Some(apart),
        webview::Store::Of(_) => None,
    }
}

/// Unless it asks for a place apart, a session has the logins that any page of
/// an agent has: those that `agent_profile` says.
#[test]
fn a_session_has_the_logins_of_the_profile_that_agents_have() {
    let Tests { mut held, own, run, login, .. } = tests();
    let chrome = adds(&mut held, run, "chrome", Setup { engine: Engine::Chrome, ..Setup::default() });
    for (shared, profile) in [(true, Profile::Person), (false, Profile::Agent)] {
        for page in [own, login] {
            assert!(matches!(held.web(page).store(shared), webview::Store::Of(of) if of == profile), "{shared}");
        }
        // Its page is made in no part of Chrome of its own.
        assert!(held.web(chrome).apart.is_none() && place(&mut held, chrome, shared).is_none());
    }
    assert_eq!(webview::Apart::there(), 0);
    assert!(!held.run_shares.has_logins(run));
}

/// Also when the person lets agents have their logins, as they do unless told
/// otherwise.
#[test]
fn an_isolated_session_never_has_the_logins_of_the_person_or_of_another_session() {
    let Tests { mut held, own, run, login, .. } = tests();
    let pages = ["one", "other"].map(|name| adds(&mut held, run, name, Setup { storage: Storage::Isolated, ..Setup::default() }));
    for shared in [true, false] {
        assert!(place(&mut held, own, shared).is_none() && place(&mut held, login, shared).is_none());
        let [one, other] = pages.map(|page| place(&mut held, page, shared).unwrap());
        assert!(!one.is(&other));
        assert!(place(&mut held, pages[0], shared).unwrap().is(&one), "a view made again finds them there");
    }
}

#[test]
fn a_login_is_shared_only_within_a_run_and_by_those_who_asked() {
    let Tests { mut held, terminal, run, login, .. } = tests();
    let alone = adds(&mut held, run, "alone", Setup { storage: Storage::Isolated, ..Setup::default() });
    let shares = |held: &mut Held, run, name| {
        let setup = Setup { storage: Storage::SharedAuth, ..Setup::default() };
        adds(held, run, name, setup)
    };
    let other = starts(&mut held, terminal, 2);
    let pages = [shares(&mut held, run, "signs-in"), shares(&mut held, run, "pays"), shares(&mut held, other, "pays")];
    let [first, second, elsewhere] = pages.map(|page| place(&mut held, page, true).unwrap());
    assert!(first.is(&second));
    assert!(!first.is(&elsewhere) && !first.is(&place(&mut held, alone, true).unwrap()));
    assert!(place(&mut held, login, true).is_none(), "one that did not ask has it not");

    // The one that signed in is gone: the next has its login still.
    let _ = held.close(&pages[..2]);
    let again = shares(&mut held, run, "pays-more");
    assert!(place(&mut held, again, true).unwrap().is(&first));
    // Not once the run is closed.
    let now = held.now;
    held.swarm.close_run(run, now);
    let gone = held.swarm.ended_pages().0;
    let _ = held.close(&gone);
    held.run_shares.forget_closed(&held.swarm);
    assert!(!held.run_shares.place(run, Storage::SharedAuth).unwrap().is(&first));
    assert!(held.run_shares.place(other, Storage::SharedAuth).unwrap().is(&elsewhere));
}

/// It is asked for once in a run, and is not known outside of it.
#[test]
fn an_always_counts_for_the_sessions_of_its_run_and_for_nobody_else() {
    use sitesettings::Kind::{Camera, Location, Microphone};
    let mut held = Held::new();
    let (one, other) = (starts(&mut held, 3, 2), starts(&mut held, 3, 2));
    let persons = browsing::Shared::default();
    persons.hosts.allow("docs.nyx.test");
    let hosts = |held: &mut Held, run| held.run_shares.pages(run, &persons).hosts;
    hosts(&mut held, one).allow("bank.test");
    assert!(hosts(&mut held, one).contains("bank.test") && hosts(&mut held, one).contains("docs.nyx.test"));
    assert!(hosts(&mut held, other).contains("docs.nyx.test") && !hosts(&mut held, other).contains("bank.test"));
    assert!(!persons.hosts.contains("bank.test"));

    held.run_shares.permit(one, "bank.test", &[Camera, Microphone]);
    let permitted = |held: &Held, run, host: &str, kinds: &[sitesettings::Kind]| held.run_shares.permitted(run, host, kinds);
    assert!(permitted(&held, one, "bank.test", &[Camera]) && permitted(&held, one, "bank.test", &[Camera, Microphone]));
    // Another kind, another site, another run, and what is no kind at all.
    assert!(!permitted(&held, one, "bank.test", &[Camera, Location]) && !permitted(&held, one, "docs.nyx.test", &[Camera]));
    assert!(!permitted(&held, other, "bank.test", &[Camera]) && !permitted(&held, one, "bank.test", &[]));

    let now = held.now;
    held.swarm.close_run(one, now);
    held.run_shares.forget_closed(&held.swarm);
    assert!(!permitted(&held, one, "bank.test", &[Camera]) && !hosts(&mut held, one).contains("bank.test"));
}

#[test]
fn what_a_session_downloaded_is_named_until_the_last_one_closes() {
    let Tests { mut held, login, search, .. } = tests();
    held.offers(login, 5);
    let offer = held.downloads.take_offer(5).unwrap();
    held.downloads.start(offer, "/nonexistent/report.pdf".into(), held.now);
    assert_eq!(held.downloads.end(5, Ok(1), 0), Some(None), "no list has it");
    assert!(!held.close(&[login]).band);
    assert!(held.downloads.band().is_some());
    assert!(held.close(&[search]).band);
    assert!(held.downloads.band().is_none());
}

/// What a task comes to is in its result, whatever becomes of its page.
#[test]
fn a_step_that_the_end_of_a_task_cut_off_is_kept_with_its_result() {
    let Tests { mut held, run, login, search, .. } = tests();
    let (waits, others) = (held.busy(login), held.busy(search));
    let (login, now) = (session(&held, run, "login"), held.now);
    let ended = held.teardown().end_attempt(login, (Outcome::TimedOut, Some("its 600 s are over".into())), now);
    assert_eq!(ended.unwrap().0, 3);
    assert!(held.teardown().end_attempt(login, (Outcome::Cancelled, None), now).is_none(), "it ends once");
    assert!(held.said(waits).iter().all(|said| said.starts_with("cancelled  ")));
    let _ = held.close(&[search]);
    assert_eq!(held.said(others).map(|said| said.starts_with("error  session closed: s_search")), [true; 3]);
    let told: serde_json::Value = serde_json::from_str(&held.swarm.results(run, now).print(true)).unwrap();
    for (n, outcome) in [(0, "timed-out"), (1, "cancelled")] {
        assert_eq!((told[n]["outcome"].as_str(), told[n]["interrupted"]["command"].as_str()), (Some(outcome), Some("open docs.nyx.test")));
    }
}

#[test]
fn pages_of_a_run_tile_its_tab() {
    let tab = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let mut tree = Tree::new(1);
    let mut sides = Vec::new();
    for new in 2..=8 {
        let (beside, split) = roomiest(&tree.layout(tab, 0.0)).unwrap();
        sides.push((beside, split));
        tree.split(beside, new, split);
    }
    use Split::{Down, Right};
    assert_eq!(sides, [(1, Right), (1, Down), (2, Down), (1, Right), (3, Right), (2, Right), (4, Right)]);
    // Eight of one size.
    assert!(tree.layout(tab, 0.0).iter().all(|(_, r)| (r.w, r.h) == (300.0, 400.0)));
    assert_eq!(roomiest(&[]), None);
}

/// A page that opens a window while the person has it gives an address to go to,
/// which is loaded in place of it (see `App::browser_events`).
#[test]
fn a_window_a_session_opens_is_no_page_of_its_own_while_the_agent_drives() {
    let Tests { mut held, login, .. } = tests();
    let now = held.now;
    held.command(login, Command::Open("https://docs.nyx.test/".into()));
    let page: &mut Page = &mut held.web(login).page;
    assert!(matches!(page.new_window("https://docs.nyx.test/more", false, now), browsing::Window::Here(_)));
}
