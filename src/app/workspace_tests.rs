//! That each way to make a pane gives it a number of its own (see
//! `workspace::PaneIds`), with real panes and the events they send.

use super::*;
use config::Shell;
use session::Node;

/// The longest a program here may take to do its little.
const PATIENCE: Duration = Duration::from_secs(20);

/// Pane `id` as the app makes it, in no window: `program` runs in it, and what
/// happens there goes to `events`.
pub(super) fn pane_running(id: PaneId, program: &str, events: &mpsc::Sender<UserEvent>) -> Pane {
    let pty = Pty::spawn(&nyx_pty::Command::new(program), WindowSize::new(80, 24), Default::default()).unwrap();
    pane_on(id, pty, events)
}

pub(super) fn pane_on(id: PaneId, pty: Pty, events: &mpsc::Sender<UserEvent>) -> Pane {
    let (config, events) = (Config::default(), events.clone());
    let send = move |event| drop(events.send(event));
    Pane::start(id, pty, (WindowId::dummy(), (80, 24), Rect::default()), (&config, &config.colors.theme()), send).unwrap()
}

/// The end of a program, the last a pane tells: whose, and the event.
fn exit(events: &mpsc::Receiver<UserEvent>) -> (u64, nyx_pty::Event) {
    loop {
        if let UserEvent::Pty(id, event @ nyx_pty::Event::Exit(_)) = events.recv_timeout(PATIENCE).unwrap() {
            return (id, event);
        }
    }
}

/// A NyX whose first shell runs `words`.
fn first_shell(words: &[&str], ids: &mut PaneIds) -> Option<(PaneId, Pty)> {
    let shell = Some(Shell::Words(words.iter().map(|w| w.to_string()).collect()));
    let reach = startup::Reach { socket: Some("/nonexistent/socket".into()), exe: Some("/nonexistent/nyx".into()) };
    startup::first_shell(&Config { shell, ..Config::default() }, None, &reach, (80, 24), ids)
}

#[test]
fn the_first_shell_was_told_the_number_its_pane_gets() {
    let (tx, events) = mpsc::channel();
    let (id, pty) = first_shell(&["/bin/sh", "-c", "printf %s \"$NYX_PANE\""], &mut PaneIds::new()).unwrap();
    let pane = pane_on(id, pty, &tx);
    assert_eq!(exit(&events).0, pane.id);
    let guard = pane.term.lock();
    let told: String = guard.term.row(0).unwrap().cells().iter().map(|c| c.ch).collect();
    assert_eq!(told.trim(), instance::pane_ref(pane.id));
}

#[test]
fn a_first_shell_that_does_not_start_leaves_its_number_to_the_first_pane() {
    let mut ids = PaneIds::new();
    assert!(first_shell(&["/nonexistent/shell"], &mut ids).is_none());
    // Which is the one that says what is wrong with the config.
    assert!(ids.fresh().is_first());
}

#[test]
fn a_restored_tab_has_the_early_shell_and_new_numbers() {
    let mut ids = PaneIds::new();
    let early = ids.fresh().get();
    let split = || Node::Split { split: session::SplitDir::Right, ratio: 0.5 };
    let shell = || Node::Pane { cwd: None, edit: None };
    let page = session::WebPage { url: "https://a.test/".into(), agent: false, chrome: false, state: String::new() };
    let panes = vec![split(), Node::Web { cwd: None, page }, split(), shell(), shell()];
    // The focus is saved as a place in reading order, not as a number.
    let saved = TabState { name: None, focus: 2, panes, kept: Vec::new() };

    let (tab, fresh) = numbered(&saved, Some(early), &mut ids).unwrap();
    assert_eq!((tab.tree.ids(), tab.focus), (vec![2, early, 3], 3));
    // The early shell has its pane already.
    assert_eq!(fresh.len(), 2);
    assert!([2, 3].iter().all(|number| fresh[number].get() == *number));
    let (tab, _) = numbered(&saved, None, &mut ids).unwrap();
    assert_eq!(tab.tree.ids(), [4, 5, 6]);
}

#[test]
fn a_tab_that_cannot_be_restored_uses_no_number() {
    let mut ids = PaneIds::new();
    let shell = || Node::Pane { cwd: None, edit: None };
    // Two panes and nothing that splits them.
    let saved = TabState { name: None, focus: 0, panes: vec![shell(), shell()], kept: Vec::new() };
    assert!(numbered(&saved, None, &mut ids).is_none());
    assert!(ids.fresh().is_first());
}

/// Whatever a pane sends names it by its number, and is looked up by that when
/// its turn comes: after the pane was closed, or replaced as a page is by one of
/// the other engine.
#[test]
fn what_a_closed_pane_still_tells_reaches_no_pane_made_after_it() {
    let (tx, events) = mpsc::channel();
    let (mut ids, mut panes) = (PaneIds::new(), HashMap::new());
    let mut open = |panes: &mut HashMap<u64, Pane>, program: &str| {
        let pane = pane_running(ids.fresh(), program, &tx);
        let id = pane.id;
        panes.insert(id, pane);
        id
    };
    let stays = open(&mut panes, "/bin/cat");
    let mut tree = Tree::new(stays);

    let split = open(&mut panes, "/usr/bin/true");
    tree.split(stays, split, Split::Right);
    // Told, but the app has not come to it when the pane is closed.
    let late = exit(&events);
    assert_eq!(late.0, split);
    tree.remove(split);
    panes.remove(&split);
    let again = open(&mut panes, "/usr/bin/true");
    tree.split(stays, again, Split::Right);
    assert!(!panes.contains_key(&late.0) && !tree.contains(late.0));

    let late = exit(&events);
    assert_eq!(late.0, again);
    let instead = open(&mut panes, "/bin/cat");
    tree.replace(again, instead);
    panes.remove(&again);
    assert!(!panes.contains_key(&late.0) && !tree.contains(late.0));
    assert_eq!(tree.ids(), [stays, instead]);
}
