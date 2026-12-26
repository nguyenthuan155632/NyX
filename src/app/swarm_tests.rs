//! That the pages of sessions are nobody else's (see `swarm`): real panes with
//! real pages, held as in `teardown_tests`.

use super::swarm::roomiest;
use super::teardown_tests::Held;
use super::*;
use crate::swarm::{Refused, RunId, Setup, Storage};
use browsing::{Command, Driver, Engine, Page, Profile};

const HAND: &str = "error  session closed: s_login takes no more commands";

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
    let (run, _) = held.swarm.start(terminal, "suite", 2).unwrap();
    let [login, search] = ["login", "search"].map(|name| {
        let (member, _) = held.swarm.create(run, name, Default::default(), Ok(())).unwrap();
        held.session_page(member)
    });
    Tests { held, terminal, own, run, login, search }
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
    let session = held.swarm.task(run, "login").unwrap().session;

    let left = held.close(&[login]);
    assert_eq!(held.said(waits), [HAND; 3]);
    assert!(left.pages.is_empty());
    assert_eq!(held.swarm.live(session), Err(Refused::SessionClosed("s_login".into())));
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
    let (theirs, _) = held.swarm.start(other, "other", 2).unwrap();
    let (member, _) = held.swarm.create(theirs, "login", Default::default(), Ok(())).unwrap();
    let stays = held.session_page(member);
    let (waits, goes_on) = (held.busy(login), held.busy(stays));

    let mut pages = held.swarm.terminals_ended(&[terminal]);
    pages.sort();
    assert_eq!(pages, [login, search]);
    let left = held.close(&pages);
    assert!(left.pages.is_empty(), "none is left to the person");
    assert_eq!(held.said(waits), [HAND; 3]);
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
    let effects = held.web(login).page.cancel(now);
    held.answers(effects);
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

/// Whose cookies and logins the page has; `None` for those of a profile.
fn place(held: &mut Held, page: u64, shared: bool) -> Option<webview::Apart> {
    match held.web(page).store(shared) {
        webview::Store::Apart(apart) => Some(apart),
        webview::Store::Of(_) => None,
    }
}

/// Also when the person lets agents have their logins, as they do unless told
/// otherwise.
#[test]
fn a_session_never_has_the_logins_of_the_person_or_of_another_session() {
    let Tests { mut held, own, login, search, .. } = tests();
    for shared in [true, false] {
        assert!(place(&mut held, own, shared).is_none());
        let [one, other] = [login, search].map(|page| place(&mut held, page, shared).unwrap());
        assert!(!one.is(&other));
        assert!(place(&mut held, login, shared).unwrap().is(&one), "a view made again finds them there");
    }
}

#[test]
fn a_login_is_shared_only_within_a_run_and_by_those_who_asked() {
    let Tests { mut held, terminal, run, login, .. } = tests();
    let shares = |held: &mut Held, run, name| {
        let setup = Setup { storage: Storage::SharedAuth, ..Setup::default() };
        let (member, _) = held.swarm.create(run, name, setup, Ok(())).unwrap();
        held.session_page(member)
    };
    let (other, _) = held.swarm.start(terminal, "other", 2).unwrap();
    let pages = [shares(&mut held, run, "signs-in"), shares(&mut held, run, "pays"), shares(&mut held, other, "pays")];
    let [first, second, elsewhere] = pages.map(|page| place(&mut held, page, true).unwrap());
    assert!(first.is(&second));
    assert!(!first.is(&elsewhere) && !first.is(&place(&mut held, login, true).unwrap()));

    // The one that signed in is gone: the next has its login still.
    let _ = held.close(&pages[..2]);
    let again = shares(&mut held, run, "pays-more");
    assert!(place(&mut held, again, true).unwrap().is(&first));
    // Not once the run is closed.
    let gone = held.swarm.close_run(run);
    let _ = held.close(&gone);
    held.run_logins.forget_closed(&held.swarm);
    assert!(!held.run_logins.place(run, Storage::SharedAuth).is(&first));
    assert!(held.run_logins.place(other, Storage::SharedAuth).is(&elsewhere));
}

/// What was allowed before a session was made it can do too; what is allowed in
/// it is for itself.
#[test]
fn an_always_in_one_session_is_not_one_in_another() {
    let shared = browsing::Shared::default();
    shared.hosts.allow("docs.nyx.test");
    let one = shared.hosts.apart();
    one.allow("bank.test");
    let other = shared.hosts.apart();
    assert!(one.contains("docs.nyx.test") && other.contains("docs.nyx.test"));
    assert!(!other.contains("bank.test") && !shared.hosts.contains("bank.test"));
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
