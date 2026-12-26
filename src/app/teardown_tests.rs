//! What panes leave behind when they go (see `teardown`): real panes with real
//! pages, and something else in place of the views, which need a window.

use super::teardown::{Left, Teardown};
use super::workspace_tests::pane_running;
use super::*;
use browsing::{Command, Driver, Effect, Engine, Profile};
use nyx_pty::{WriteError, Writer};
use std::cell::RefCell;
use std::rc::Rc;

const CLOSED: &str = "error  the page was closed";
const ENDED: &str = "error  the terminal of this page ended";

/// The views that went, in turn: which, of what pane, and whether that was gone
/// by then.
type Went = Rc<RefCell<Vec<(&'static str, u64, bool)>>>;

pub(super) struct Stand {
    what: &'static str,
    pane: u64,
    program: Writer,
    went: Went,
}

impl Drop for Stand {
    fn drop(&mut self) {
        let gone = self.program.write(&b"\n"[..]) == Err(WriteError::Closed);
        self.went.borrow_mut().push((self.what, self.pane, gone));
    }
}

/// What the app holds of its panes.
pub(super) struct Held {
    ids: PaneIds,
    events: (mpsc::Sender<UserEvent>, mpsc::Receiver<UserEvent>),
    pub(super) panes: HashMap<u64, Pane>,
    views: HashMap<u64, Stand>,
    browsers: HashMap<u64, Stand>,
    pub(super) tickets: webpanes::Tickets,
    pub(super) swarm: crate::swarm::Swarm,
    pub(super) line: Line,
    pub(super) run_shares: RunShares,
    pub(super) downloads: webdownloads::Tray,
    went: Went,
    pub(super) now: Instant,
    /// Who sent the command of each ticket.
    from: HashMap<u64, webpanes::Asker>,
}

impl Held {
    pub(super) fn new() -> Held {
        Held {
            ids: PaneIds::new(),
            events: mpsc::channel(),
            panes: HashMap::new(),
            views: HashMap::new(),
            browsers: HashMap::new(),
            tickets: Default::default(),
            swarm: Default::default(),
            line: Default::default(),
            run_shares: Default::default(),
            downloads: Default::default(),
            went: Default::default(),
            now: Instant::now(),
            from: HashMap::new(),
        }
    }

    pub(super) fn terminal(&mut self) -> u64 {
        let pane = pane_running(self.ids.fresh(), "/bin/cat", &self.events.0);
        let id = pane.id;
        self.panes.insert(id, pane);
        id
    }

    /// A page that no view was made for yet.
    fn unseen(&mut self, kind: (Profile, Engine), owner: Option<u64>) -> u64 {
        let id = self.terminal();
        let web = Web::new(kind, owner.map(|o| (o, "claude".to_string())), &Default::default());
        self.panes.get_mut(&id).unwrap().web = Some(web);
        id
    }

    pub(super) fn page(&mut self, profile: Profile, owner: Option<u64>) -> u64 {
        let id = self.unseen((profile, Engine::WebKit), owner);
        let view = self.stand("page", id);
        self.browsers.insert(id, view);
        id
    }

    /// The page of a session that has its slot, as `App::open_session_page` makes
    /// it.
    pub(super) fn session_page(&mut self, of: crate::swarm::Member) -> u64 {
        let id = self.page(Profile::Agent, None);
        self.swarm.page_opened(of.session, id);
        let crate::swarm::Setup { engine, storage, .. } = self.swarm.setup(of.session).unwrap();
        let (apart, shared) = (self.run_shares.place(of.run, storage), self.run_shares.pages(of.run, &Default::default()));
        *self.web(id) = Web::of_session(of, engine, "claude".into(), apart, &shared);
        id
    }

    fn stand(&self, what: &'static str, pane: u64) -> Stand {
        Stand { what, pane, program: self.panes[&pane].pty.writer(), went: self.went.clone() }
    }

    pub(super) fn web(&mut self, id: u64) -> &mut Web {
        self.panes.get_mut(&id).unwrap().web.as_mut().unwrap()
    }

    /// Its ticket. What the page wants of its view meanwhile is left out.
    pub(super) fn command(&mut self, page: u64, command: Command) -> u64 {
        let web = self.web(page);
        // Which terminal a session has is not looked at here.
        let from = webpanes::Asker { terminal: web.owner.unwrap_or_default(), session: web.session.as_ref().map(|s| s.session) };
        let ticket = self.tickets.open(page, from, self.now);
        self.from.insert(ticket, from);
        self.carry_out(page, ticket, command);
        ticket
    }

    /// The ticket of a command of `session` that has no page to go to yet.
    pub(super) fn holds(&mut self, session: crate::swarm::SessionId) -> u64 {
        let from = webpanes::Asker { terminal: 0, session: Some(session) };
        let ticket = self.tickets.hold(from, self.now);
        self.from.insert(ticket, from);
        ticket
    }

    pub(super) fn carry_out(&mut self, page: u64, ticket: u64, command: Command) {
        let now = self.now;
        let effects = self.web(page).page.command(ticket, "claude", command, None, now);
        self.answers(effects);
    }

    /// An agent's page with a command under way, one after it, and one that
    /// waits for the person.
    pub(super) fn busy(&mut self, page: u64) -> [u64; 3] {
        let now = self.now;
        self.web(page).page.permission(9, "docs.nyx.test".into(), webview::browser::Permission::Camera, now);
        let tickets = [Command::Open("https://docs.nyx.test/".into()), Command::Read(vec![]), Command::Wait(Some(1))].map(|c| self.command(page, c));
        assert_eq!(self.said(tickets), tickets.map(|t| format!("pending {t}")));
        tickets
    }

    pub(super) fn answers(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            if let Effect::Reply { ticket, text } = effect {
                self.tickets.reply(ticket, text, self.now);
            }
        }
    }

    pub(super) fn said<const N: usize>(&mut self, tickets: [u64; N]) -> [String; N] {
        tickets.map(|t| self.tickets.ask(&t.to_string(), self.from[&t], self.now))
    }

    /// The page of a download that is asked about.
    pub(super) fn offers(&mut self, page: u64, id: u64) {
        let now = self.now;
        let private = !self.web(page).kept();
        self.web(page).page.began(id, now);
        self.web(page).page.download(id, "report.pdf", "files.test", false, now, now);
        self.downloads.offer(webdownloads::Offer { id, pane: page, name: "report.pdf".into(), host: "files.test".into(), private });
    }

    pub(super) fn teardown(&mut self) -> Teardown<'_, Stand, Stand> {
        Teardown {
            panes: &mut self.panes,
            views: &mut self.views,
            browsers: &mut self.browsers,
            tickets: &mut self.tickets,
            swarm: &mut self.swarm,
            line: &mut self.line,
            downloads: &mut self.downloads,
        }
    }

    pub(super) fn close(&mut self, ids: &[u64]) -> Left {
        let now = self.now;
        self.teardown().close(ids, now)
    }
}

#[test]
fn a_page_that_closes_answers_each_command_and_goes_before_its_views() {
    let mut held = Held::new();
    let terminal = held.terminal();
    let page = held.page(Profile::Agent, Some(terminal));
    let preview = held.stand("preview", page);
    held.views.insert(page, preview);
    let tickets = held.busy(page);
    webpanes::set_takes(page, webpanes::Takes { asking: true, closing: true });

    let left = held.close(&[page]);
    assert_eq!(held.said(tickets), [CLOSED; 3]);
    assert!(left.pages.is_empty(), "nothing is asked of a view that goes");
    assert!(held.panes.contains_key(&terminal) && !held.panes.contains_key(&page));
    assert_eq!(*held.went.borrow(), [("preview", page, true), ("page", page, true)]);
    assert!(!webpanes::takes_key(page, "\r", true, false, false, false));
    // The view got that far, and tells it only now.
    held.answers(tickets.map(|ticket| Effect::Reply { ticket, text: "ok  “Surface”".into() }).into());
    assert_eq!(held.said(tickets), [CLOSED; 3]);
}

/// As `App::show_page_in` does it: the new pane is there before the old one
/// goes, with the same terminal.
#[test]
fn a_page_in_the_other_engine_starts_with_nothing_of_the_one_before() {
    let mut held = Held::new();
    let terminal = held.terminal();
    let old = held.page(Profile::Agent, Some(terminal));
    let tickets = held.busy(old);
    let new = held.unseen((Profile::Agent, Engine::Chrome), None);
    held.web(new).owner = Some(terminal);

    let left = held.close(&[old]);
    assert_eq!(held.said(tickets), [CLOSED; 3]);
    assert!(left.pages.is_empty(), "the new page is not left");
    assert_eq!(held.web(new).owner, Some(terminal), "which can go on with it");
    assert!(held.browsers.is_empty(), "its view is made when it shows");
    assert_eq!(*held.went.borrow(), [("page", old, true)]);

    let next = held.command(new, Command::Open("https://docs.nyx.test/".into()));
    // Late, of the old view: no pane has its number, and no command waits.
    assert!(!held.panes.contains_key(&old));
    held.answers(tickets.map(|ticket| Effect::Reply { ticket, text: "ok  “Surface”".into() }).into());
    assert_eq!(held.said(tickets), [CLOSED; 3]);
    assert_eq!(held.said([next]), [format!("pending {next}")]);
}

#[test]
fn a_page_that_loses_its_terminal_stays_and_is_the_persons() {
    // It closes, or ends so early that its pane stays with a notice.
    for closes in [true, false] {
        let mut held = Held::new();
        let (terminal, other) = (held.terminal(), held.terminal());
        let page = held.page(Profile::Agent, Some(terminal));
        let others = held.page(Profile::Agent, Some(other));
        let (tickets, goes_on) = (held.busy(page), held.busy(others));

        let now = held.now;
        let pages = if closes { held.close(&[terminal]).pages } else { held.teardown().terminals_ended(&[terminal], now) };
        assert_eq!(held.said(tickets), [ENDED; 3]);
        assert_eq!(held.panes.contains_key(&terminal), !closes);
        let [(at, effects)] = &pages[..] else { panic!("{pages:?}") };
        assert_eq!(*at, page);
        // The rest is for its view, which is there.
        assert!(effects.contains(&Effect::Redraw) && !effects.iter().any(|e| matches!(e, Effect::Reply { .. })), "{effects:?}");
        assert!(held.browsers.contains_key(&page) && held.went.borrow().is_empty());
        let web = held.web(page);
        assert_eq!((web.owner, web.page.view().driver), (None, &Driver::Person));
        assert!(web.asks(), "what the page itself asked is still the person's to answer");

        // Late: the page got there, and the person answers.
        let state = browsing::State { url: "https://docs.nyx.test/".into(), title: "Surface".into(), ..Default::default() };
        let mut late = web.page.changed(state, now);
        late.extend(web.page.committed(now));
        late.extend(web.page.finished(now));
        for tag in 0..20 {
            late.extend(web.page.evaluated(tag, Ok("{}".into()), now));
        }
        late.extend(web.page.withdrawn(9));
        assert!(!late.iter().any(|e| matches!(e, Effect::Reply { .. })), "{late:?}");
        assert_eq!(held.said(tickets), [ENDED; 3]);

        assert_eq!(held.web(others).owner, Some(other));
        assert_eq!(held.said(goes_on), goes_on.map(|t| format!("pending {t}")));
    }
}

/// A tab, or a window.
#[test]
fn a_page_that_closes_with_its_terminal_is_closed_and_not_left() {
    for page_first in [true, false] {
        let mut held = Held::new();
        let terminal = held.terminal();
        let page = held.page(Profile::Agent, Some(terminal));
        let persons = held.page(Profile::Person, None);
        let stays = held.page(Profile::Person, None);
        let tickets = held.busy(page);
        let ids = if page_first { [page, persons, terminal] } else { [terminal, persons, page] };

        let left = held.close(&ids);
        assert_eq!(held.said(tickets), [CLOSED; 3]);
        assert!(left.pages.is_empty());
        assert_eq!(held.panes.keys().collect::<Vec<_>>(), [&stays]);
        assert_eq!(held.browsers.keys().collect::<Vec<_>>(), [&stays]);
        let mut went = held.went.take();
        went.sort();
        assert_eq!(went, [("page", page, true), ("page", persons, true)]);
    }
}

#[test]
fn a_file_a_page_offered_is_refused_when_nobody_can_say_yes_any_more() {
    let mut held = Held::new();
    let terminal = held.terminal();
    let (closes, stays) = (held.page(Profile::Agent, Some(terminal)), held.page(Profile::Agent, Some(terminal)));
    held.offers(closes, 5);
    held.offers(stays, 6);
    let tickets = [closes, stays].map(|page| held.command(page, Command::Wait(Some(1))));

    let left = held.close(&[closes, terminal]);
    assert_eq!(held.said(tickets), [CLOSED, ENDED]);
    // Its view refuses it as it goes. That of the other is told to.
    assert!(held.downloads.take_offer(5).is_none() && held.downloads.take_offer(6).is_some());
    let [(at, effects)] = &left.pages[..] else { panic!("{:?}", left.pages) };
    assert_eq!(*at, stays);
    assert!(effects.contains(&Effect::Download { id: 6, go: false }), "{effects:?}");
    // Which comes too late for one that was here already.
    let now = held.now;
    let late = held.web(stays).page.downloaded(6, Ok(Path::new("/nonexistent/report.pdf")), now);
    held.answers(late);
    assert_eq!(held.said(tickets), [CLOSED, ENDED]);
}

#[test]
fn what_private_pages_downloaded_goes_with_the_last_of_them() {
    let mut held = Held::new();
    let pages = [(); 2].map(|()| held.page(Profile::Private, None));
    held.offers(pages[0], 5);
    let offer = held.downloads.take_offer(5).unwrap();
    held.downloads.start(offer, "/nonexistent/report.pdf".into(), held.now);
    assert_eq!(held.downloads.end(5, Ok(1), 0), Some(None), "no list has it");

    assert!(!held.close(&pages[..1]).band);
    assert!(held.downloads.band().is_some(), "the other still shows it");
    assert!(held.close(&pages[1..]).band);
    assert!(held.downloads.band().is_none());
}
