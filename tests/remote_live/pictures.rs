//! Pictures that a phone sends: for an agent, and for a terminal. Where the config
//! file of the NyX has `take_pictures = false`, that it takes none.

use nyx_remote::{Mime, PictureSource, RequestError, Uploaded};
use nyx_sight::Image;

use super::*;

/// A reply with pictures takes longer than one without.
pub(super) const HANDS: Duration = Duration::from_secs(20);

/// The letters of "MANGO", five by seven.
const WORD: [[&str; 7]; 5] = [
    ["#   #", "## ##", "# # #", "#   #", "#   #", "#   #", "#   #"],
    [" ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
    ["#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #"],
    [" ### ", "#   #", "#    ", "# ###", "#   #", "#   #", " ### "],
    [" ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
];

/// The word in black on white, `dot` pixels for each of its squares.
pub(super) fn drawn(dot: usize) -> Vec<u8> {
    let (width, height) = ((5 * 6 + 3) * dot, 11 * dot);
    let mut rgb = vec![255; width * height * 3];
    for (n, letter) in WORD.iter().enumerate() {
        for (y, row) in letter.iter().enumerate() {
            for (x, _) in row.bytes().enumerate().filter(|(_, square)| *square == b'#') {
                for line in 0..dot {
                    let from = (((y + 2) * dot + line) * width + (n * 6 + 2 + x) * dot) * 3;
                    rgb[from..from + dot * 3].fill(0);
                }
            }
        }
    }
    Image { width: width as u32, height: height as u32, rgb }.to_png().unwrap()
}

pub(super) fn why<T: std::fmt::Debug>(result: Result<T, RequestError>) -> String {
    match result {
        Err(RequestError::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

/// The files that phones sent, the newest last. The test looks for them by itself:
/// no phone is told where they are.
pub(super) fn kept() -> Vec<std::path::PathBuf> {
    let folders = std::fs::read_dir(home("Library/Caches/Nyx/phone-uploads")).into_iter().flatten();
    let mut files: Vec<_> = folders.flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap()).map(Result::unwrap).collect();
    files.sort_by_key(|file| file.metadata().unwrap().modified().unwrap());
    files.into_iter().map(|file| file.path()).collect()
}

pub(super) fn takes_none() -> bool {
    std::fs::read_to_string(home(".config/nyx/config.toml")).is_ok_and(|config| config.contains("take_pictures = false"))
}

/// What the stand-in read, on one line.
fn read(desk: &Desk) -> String {
    std::fs::read_to_string(home(&format!("log.{}", desk.pane))).unwrap()
}

pub(super) fn has_read(desk: &Desk, all: &str) {
    let end = Instant::now() + SECS(2);
    while read(desk) != all && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(read(desk), all);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_sends_a_picture_to_an_agent_and_to_a_terminal() {
    let (addr, paired) = paired("Sending phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    assert!(session.welcome().has(feature::UPLOAD));
    let png = drawn(8);
    if takes_none() {
        let refused = why(session.upload(&png, Mime::Png, None, WAIT));
        println!("{refused}");
        assert!(refused.contains("turn on “Let phones send pictures and files”"));
        told(&["remote", "remove", &paired.device_id.to_string()]);
        return;
    }
    let Uploaded { file, width, height, .. } = session.upload(&png, Mime::Png, Some("../Login screen.png"), WAIT).unwrap();
    assert_eq!((width, height), (Some(264), Some(88)));
    let path = kept().pop().expect("a file");
    println!("{file} is {}", path.display());
    assert!(path.ends_with("Login-screen.png") && std::fs::read(&path).unwrap() == png && !file.contains('/'));

    // A shell gets the path, and does not run it.
    assert!(why(session.agent_reply_with(id, "look", std::slice::from_ref(&file), HANDS)).contains("no agent"));
    session.term_type(id, "wc -c ", WAIT).unwrap();
    session.term_paste_file(id, &file, WAIT).unwrap();
    std::thread::sleep(SECS(1));
    let screen = |session: &Session| session.term_open(id, WAIT).unwrap().lines.iter().map(text).collect::<String>();
    let (counted, shown) = (format!("{} /", png.len()), screen(&session));
    println!("{shown}");
    assert!(shown.contains(&format!("wc -c {}", path.display())) && !shown.contains(&counted), "Return was pressed");
    session.term_type(id, "\r", WAIT).unwrap();
    std::thread::sleep(SECS(1));
    assert!(screen(&session).contains(&counted), "{}", screen(&session));
    assert!(why(session.term_paste_file(id, "made-up", WAIT)).contains("send it again"));

    // An agent gets each path as a paste of its own, then the text, then Return.
    let mut desk = Desk::new(session, id, "claude");
    desk.tells("session_start");
    desk.state_is(State::Idle);
    let second = desk.session.upload(&png, Mime::Png, None, WAIT).unwrap().file;
    let files = [file, second];
    let paths = [path, kept().pop().unwrap()].map(|path| path.display().to_string());
    assert!(paths[1].ends_with("/picture.png"));
    desk.session.agent_reply_with(id, " Both are cut off ", &files, HANDS).unwrap();
    let pasted = |text: &str| format!("<esc>[200~{text}<esc>[201~");
    let all = format!("{}{}{}<return>", pasted(&paths[0]), pasted(&paths[1]), pasted("Both are cut off"));
    has_read(&desk, &all);
    // Without a word.
    desk.session.agent_reply_with(id, "", &files[..1], HANDS).unwrap();
    let all = format!("{all}{}<return>", pasted(&paths[0]));
    has_read(&desk, &all);

    // While it asks something nothing of it gets there.
    desk.tells("user_prompt_submit");
    desk.tells("pre_tool_use_bash");
    let hook = desk.runs("permission_request_bash", |_| {});
    desk.opens();
    let ask = desk.asks();
    assert_eq!(why(desk.session.agent_reply_with(id, "this", &files, HANDS)), "the agent asks something now: answer that first");
    assert!(read(&desk) == all && !hook.is_over());
    desk.session.agent_deny(id, &ask, WAIT).unwrap();
    hook.printed();
    assert!(why(desk.session.agent_reply_with(id, "x", &["made-up".into()], HANDS)).contains("send it again"));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_pane_that_is_kept_on_the_mac_takes_no_picture() {
    if takes_none() {
        return println!("skipped: this NyX takes no pictures");
    }
    let (addr, paired) = paired("Pushy phone");
    let (session, _) = in_a_new_tab(&addr, &paired);
    let file = session.upload(&drawn(4), Mime::Png, None, WAIT).unwrap().file;
    let kept = |w: &Workspace| w.windows.iter().flat_map(|w| &w.tabs).find(|tab| tab.title.contains("kept")).map(|tab| tab.panes[0].id);
    session.request(Request::Watch, SECS(5)).unwrap().outcome().unwrap();
    let id = until(&session, "the tab", kept);
    let refused = [why(session.term_paste_file(id, &file, WAIT)), why(session.agent_reply_with(id, "x", &[file], HANDS))];
    println!("{refused:?}");
    assert!(refused.iter().all(|why| why.contains("on the Mac")));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_sees_a_picture_from_a_phone() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Picture phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    desk.opens();
    let file = desk.session.upload(&drawn(16), Mime::Png, Some("photo.png"), WAIT).unwrap().file;
    let began = Instant::now();
    desk.session.agent_reply_with(id, "Which word is drawn in this picture? Say only the word.", &[file], HANDS).unwrap();
    println!("handed over in {:?}\n{}", began.elapsed(), desk.shown());
    let says = |desk: &Desk| desk.view.items.iter().any(|item| matches!(item, AgentItem::Message { markdown, .. } if markdown.to_uppercase().contains("MANGO")));
    desk.wait("the word", says);
    desk.is_done();
    println!("{}", desk.shown());
    for item in &desk.view.items {
        println!("{item:?}");
    }
    // It took the picture itself, and did not have to read a file for it.
    assert!(!desk.view.items.iter().any(|item| matches!(item, AgentItem::Step(_))));

    // The conversation has it with the request, for a phone to look at.
    let with_picture = |item: &AgentItem| if let AgentItem::Prompt { id, pictures, .. } = item { Some((id.clone(), pictures.first()?.clone())) } else { None };
    let (item, picture) = desk.view.items.iter().find_map(with_picture).expect("a prompt with a picture");
    assert_eq!(picture.source, PictureSource::Prompt);
    let shown = desk.session.agent_picture(id, &item, &picture.id, 1024, WAIT).unwrap();
    println!("{picture:?}: {:?} {}x{} {} bytes", shown.mime, shown.width, shown.height, shown.data.len());
    assert_eq!((shown.width, shown.height), (528, 176));
    desk.leaves();
    desk.wait("its end", |desk| matches!(desk.view.status, AgentStatus::Stopped { .. }));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
