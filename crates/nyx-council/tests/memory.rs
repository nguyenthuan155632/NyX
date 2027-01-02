//! The memory of a project: 200 made-up decisions, and 60 questions as an agent
//! or a person would put them, each with the one that should be found.

use nyx_council::memory::*;
use nyx_council::*;

/// Title | wording | other words for it, of the agents | files | a question.
const ASKED: &str = "\
Operations instead of whole drafts | The phone sends each change of a review as an operation with a number | sync, offline, edit | src/remote/review.rs | How does an edit made offline reach the Mac?
The Mac orders what comes in | Operations are ordered by the counter of the Mac, not by a clock | clock, conflict, sequence | src/remote/order.rs | Why do we not use the clock to solve a conflict?
Polling stays off | The phone is told of news over the open socket and never asks for it | polling, push, battery | src/remote/socket.rs | Could we start polling every few seconds?
Queue of 500 | The queue of unsent operations holds 500 and then refuses | limit, backlog | crates/nyx-remote/src/queue.rs | What is the limit of the backlog?
SQLite is not used | Saved data stays in JSON files that are written anew and renamed | database, storage | src/store.rs | Should we move the storage to a database?
Atomic writes | A file is written beside the old one and renamed over it | crash, corruption, rename | src/store/write.rs | What saves us from corruption after a crash?
One process for WebKit | All pages share one content process until one of them hangs | browser, webview, memory use | src/web/process.rs | How many processes does the webview take?
Chrome only for agents | A live Chrome is opened for the page of an agent, never for daily browsing | chromium, automation | src/web/chrome.rs | When is chromium started?
Cookies belong to a profile | Each profile has its own cookies, and a swarm shares one | login, session | src/web/profile.rs | Does a login carry over between tests of a swarm?
Glyph atlas of 2048 | Glyphs are kept in one texture of 2048 by 2048 and thrown out oldest first | font, texture, eviction | src/render/atlas.rs | What happens when the texture for the font is full?
Damage by rows | Only rows that changed are drawn again | redraw, dirty | src/render/damage.rs | How do we avoid a full redraw?
Frames follow the display | A frame is drawn on the signal of the display and not on a timer | vsync, refresh, tearing | src/render/link.rs | Is there tearing at 120 Hz, or do we wait for vsync?
Scrollback on the heap | Scrollback has 10,000 lines in memory and nothing on the disk | history, buffer | crates/nyx-term/src/scroll.rs | How long is the history of a terminal?
Own parser for escapes | Escape codes are read by a state machine of ours without tables | ansi, vt100 | crates/nyx-term/src/parse.rs | Why did we write an ansi parser?
Kitty keyboard only if asked | The longer key codes are sent when a program turns them on | modifyOtherKeys, shortcuts | crates/nyx-term/src/keys.rs | Why does shift and enter send the same key code?
No tmux | Panes are our own and no tmux runs below them | multiplexer, split | src/panes.rs | Do we need a multiplexer under the panes?
Layout is a tree | A window is a tree of halves with a share each | tiling, divider | src/layout.rs | How is the place of a divider kept?
Tabs remember their folder | A restored tab starts its shell in the folder it had | restore, cwd | src/session/restore.rs | In which cwd does a restored shell start?
Settings are one TOML | There is one file of settings and no page that writes it | config, preferences | src/config.rs | Where do preferences live?
Themes are files | A theme is a TOML file in the folder of themes, read when it changes | colors, palette | src/theme.rs | How can somebody add a palette?
Git by command | Git is called as a program and not through a library | libgit2, gix | crates/nyx-git/src/run.rs | Why is libgit2 not a dependency?
Status is asked with limits | One status of Git runs at a time and a newer question waits for it | concurrency, index.lock | crates/nyx-git/src/status.rs | What prevents two git status at once?
Worktree for each seat | Every seat of a council works in a worktree of its own | checkout, isolation | crates/nyx-git/src/worktree.rs | Do two agents share a checkout?
Merge in a separate tree | Branches are joined in a tree that nobody works in | integration | crates/nyx-git/src/join.rs | Where does the integration of two branches happen?
Hunks are staged by patch | A part of a file is staged by giving Git a patch | partial, add -p | crates/nyx-git/src/stage.rs | How does staging part of a file work?
Diff with histogram | Diffs use the histogram method with words marked inside of lines | algorithm, patience | crates/nyx-git/src/diff.rs | Which algorithm makes the diffs?
Findings are tied to lines | A finding keeps its text and looks for it again when lines move | review, anchor | src/review/anchor.rs | How does a finding keep its anchor after an edit?
A finding has one owner | Who took a finding repairs it, and others see that | assignee, claim | src/review/owner.rs | Can two agents take the same assignee role for one finding?
Verify by build | A repair counts when the build has passed after it | done, proof | src/review/verify.rs | What is the proof that a repair holds?
Voice with a key from outside | The key for speech comes from the environment and is not saved | elevenlabs, secret, token | src/voice/key.rs | Where is the secret for speech stored?
Hold Fn to talk | Speech is taken while Fn is held, hands-free is a switch | microphone, dictation | src/voice/hold.rs | How does dictation start?
Sound is not kept | Recordings are thrown away when the text is there | privacy, audio | src/voice/record.rs | Is any audio written to disk?
Pairing by code | A phone is paired with a code that lives for two minutes | qr, trust | src/remote/pair.rs | How long is the qr code good for?
Keys in the keychain | The key of a paired phone is in the keychain of the Mac | credentials | src/remote/keys.rs | Where do we keep credentials of the phone?
End to end with Noise | What goes between phone and Mac is sealed by Noise with both keys | encryption, tls | crates/nyx-remote/src/noise.rs | Which encryption protects the connection?
Relay sees nothing | The relay passes sealed bytes on and keeps none | server, proxy | crates/nyx-relay/src/main.rs | What can the proxy read?
Phone names no folder | A phone picks from folders that the Mac offers and cannot name one | path, traversal | src/remote/folders.rs | Could a phone ask for any path?
Compose without libraries | The Android app uses Compose and Material and nothing else | dependencies, kotlin | android/app/build.gradle.kts | May I add a kotlin library for charts?
Notifications are quiet | Only what waits for the person makes a notification | alerts, sound | android/app/src/Notify.kt | Which alerts does the phone show?
Terminal text is sent as cells | The phone gets rows of cells and draws them by itself | streaming, video | src/remote/cells.rs | Is the terminal streamed as video?
Usage is asked once a minute | The limits of a vendor are asked at most once in a minute for all | quota, rate limit | src/usage.rs | How often do we ask for the quota?
Tokens are only read | Login tokens of agents are read for usage and never written | oauth, refresh | src/usage/token.rs | May NyX refresh an oauth token?
Skills are linked | Skills are links into the app and not copies | symlink, update | src/skills.rs | Why are skills a symlink?
Hooks speak to a socket | Hooks of agents write to a socket of the window and end at once | events, claude hooks | src/agent/hooks.rs | How do events of an agent reach the window?
Panes have a secret | A program in a pane proves itself with a secret from its environment | auth, NYX_TOKEN | src/control/auth.rs | What does auth on the control socket look like?
No telemetry | Nothing about the use of the app leaves the Mac | analytics, tracking | docs/privacy.md | Can we add analytics for the new button?
Crash reports by hand | A crash leaves a file that the person may send | panic, backtrace | src/crash.rs | What happens with a backtrace after a panic?
Updates are asked for | The app looks for an update only when the person wants it | sparkle, release | src/update.rs | Is sparkle used for a release?
Signed with a Developer ID | The bundle is signed and notarized by a script | codesign, gatekeeper | scripts/bundle.sh | Why does gatekeeper complain about my build?
Apple silicon only | There is no build for Intel | x86, universal | scripts/build.sh | Do we ship a universal binary?
Metal without a library | Drawing is done with Metal directly and not with wgpu | gpu, vulkan | src/render/metal.rs | Would wgpu give us vulkan for free?
No async runtime | Threads and channels are enough, and tokio is not taken in | futures, executor | Cargo.toml | Is there an executor for futures?
Errors are sentences | What goes wrong is told in one sentence with what to do next | messages, wording | docs/style.md | How should messages for a failure be written?
English only | All text of the repository is in English | translation, i18n | CONTRIBUTING.md | Do we want i18n?
Tests without a window | Drawing is tested by pictures made without a window | snapshot, golden | src/render/tests/mod.rs | How do golden images work in CI?
Benchmarks are kept | Each release has its numbers in the documents | regression, criterion | docs/performance.md | Where are old numbers to spot a regression?
Search runs beside | Searching in files runs in a thread that ends with the field | ripgrep, find in files | src/search.rs | Does ripgrep block typing?
Editor holds ropes | The text of an open file is a rope | large files, undo | crates/nyx-editor/src/rope.rs | How do large files stay fast while typing?
Undo by groups | What was typed without a pause is undone together | history, redo | crates/nyx-editor/src/undo.rs | What does one redo bring back?
Language servers on demand | A language server starts with the first file of its language | lsp, rust-analyzer | src/lsp/start.rs | When does rust-analyzer start?
";

const THINGS: [&str; 20] = [
    "title bar",
    "side bar",
    "status line",
    "command menu",
    "file tree",
    "minimap",
    "breadcrumb",
    "toast",
    "tooltip",
    "context menu",
    "scroll bar",
    "cursor",
    "selection",
    "link",
    "badge",
    "welcome screen",
    "about window",
    "icon",
    "drop zone",
    "zoom level",
];
const CHOICES: [(&str, &str); 7] = [
    ("has a shadow", "It is drawn with a soft shadow in light themes only"),
    ("can be hidden", "The person hides it in the menu, and it stays hidden in the next window"),
    ("is animated", "It moves for 120 ms and not at all with reduced motion"),
    (
        "has a height of its own",
        "Its height follows the size of letters and is never under 20 points",
    ),
    ("is read aloud", "It has a role and a name for those who do not see it"),
    ("has no setting", "There is one way, and nothing in the file changes it"),
    ("is the same on all screens", "On a second screen it keeps its size and its place"),
];

fn made_up() -> (Memory, Vec<(MemId, &'static str)>) {
    let (mut memory, mut asked) = (Memory::default(), Vec::new());
    let list = |text: &str| text.split(", ").map(|t| t.trim().to_owned()).collect::<Vec<_>>();
    let mut add = |title: &str, wording: &str, words, files| {
        let id = MemId(format!("m{}", memory.next()));
        let at = memory.records.len() as Millis;
        let from = (CouncilId::default(), "d1".into(), Hash::default());
        let (title, wording) = (title.to_owned(), wording.to_owned());
        memory.records.push(Remembered {
            id: id.clone(),
            title,
            wording,
            words,
            files,
            from,
            at,
            why: String::new(),
            rejected: Vec::new(),
            stances: Vec::new(),
            ruling: None,
            evidence: Vec::new(),
            reopen_if: Vec::new(),
            state: MemState::Stands,
        });
        id
    };
    for line in ASKED.lines() {
        let parts: Vec<&'static str> = line.split(" | ").collect();
        let [title, wording, words, files, question] = parts[..] else { panic!("{line}") };
        asked.push((add(title, wording, list(words), list(files)), question));
    }
    for thing in THINGS {
        for (title, wording) in CHOICES {
            let file = format!("src/ui/{}.rs", thing.replace(' ', "_"));
            add(&format!("The {thing} {title}"), wording, list(thing), vec![file]);
        }
    }
    assert_eq!((memory.records.len(), asked.len()), (200, 60));
    (memory, asked)
}

#[test]
fn of_200_decisions_the_right_one_is_found() {
    let (memory, asked) = made_up();
    let (mut first, mut offered) = (0, 0);
    for (id, text) in &asked {
        let found = memory.find(&Query { text, ..Query::default() });
        assert!(found.len() <= MAX_FOUND);
        assert!(found.iter().all(|f| f.points >= LEAST && !f.by.is_empty()));
        let place = found.iter().position(|f| f.record.id == *id);
        first += usize::from(place == Some(0));
        offered += usize::from(place.is_some());
        if place != Some(0) {
            let titles: Vec<_> = found.iter().map(|f| (&f.record.title, f.points)).collect();
            println!("{text} -> {place:?} {titles:?}");
        }
    }
    println!("{first} first, {offered} offered of {}", asked.len());
    assert!(offered >= 57, "{offered} of 60 were offered");
    assert!(first >= 52, "{first} of 60 came first");
}

#[test]
fn what_nobody_decided_is_not_found() {
    let (memory, _) = made_up();
    for text in [
        "What is for lunch?",
        "Add a comma to this sentence",
        "Is there a good name for the release party?",
        "the and of it is",
        "",
    ] {
        let found = memory.find(&Query { text, ..Query::default() });
        assert!(found.iter().all(|f| f.points < 4), "{text}: {found:?}");
    }
}

#[test]
fn a_file_leads_to_what_was_decided_of_it() {
    let (mut memory, _) = made_up();
    let files = vec!["src/remote/pair.rs".to_owned()];
    let by_file = Query { files: &files, ..Query::default() };
    let found = memory.find(&by_file);
    assert_eq!(found[0].record.title, "Pairing by code");
    assert_eq!(found[0].by, files);

    // One that was replaced is found when it is asked for, an archived one never.
    let id = found[0].record.id.clone();
    let n = memory.records.iter().position(|r| r.id == id).unwrap();
    memory.records[n].state = MemState::Replaced("m1".into());
    assert!(memory.find(&by_file).iter().all(|f| f.record.id != id));
    assert_eq!(memory.find(&Query { replaced: true, ..by_file.clone() })[0].record.id, id);
    memory.records[n].state = MemState::Archived;
    assert!(memory.find(&Query { replaced: true, ..by_file }).iter().all(|f| f.record.id != id));
}

#[test]
fn what_is_worn_comes_last_and_what_is_forgotten_is_gone() {
    let (memory, _) = made_up();
    let text = "How long is the qr code good for?";
    let id = memory.find(&Query { text, ..Query::default() })[0].record.id.clone();
    let worn = [id.clone()].into();
    let found = memory.find(&Query { text, worn, ..Query::default() });
    let place = found.iter().position(|f| f.record.id == id).unwrap();
    assert!(place == found.len() - 1 && found[place].worn);

    let file: String = memory.records.iter().flat_map(|r| [r.line(), "\n".into()]).collect();
    assert_eq!(Memory::read(&file), memory);
    let file = forget(&file, &id);
    let after = Memory::read(&file);
    assert_eq!((after.records.len(), after.unread), (199, 0));
    assert!(after.get(&id).is_none() && !file.contains("Pairing by code"));
}
