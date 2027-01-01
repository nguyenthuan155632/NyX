use std::path::Path;

use super::*;

/// A folder of its own, with a repository `shop` and `shop/web` in it.
struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nyx-sessions-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("shop/.git")).unwrap();
        std::fs::create_dir_all(path.join("shop/web")).unwrap();
        Self(path)
    }

    fn open(&self, folders: &[&str]) -> Open {
        Open { folders: folders.iter().map(|folder| self.0.join(folder)).collect(), ..Open::default() }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new(folder: &Path, program: &str) -> NewSession {
    NewSession { window: 1, folder: id(folder), program: program.into(), ..NewSession::default() }
}

fn some(word: &str) -> Option<String> {
    Some(word.into())
}

#[test]
fn a_phone_is_offered_what_is_open_and_the_repository_around_it() {
    let work = Work::new("offer");
    let mut open = work.open(&["shop/web", "gone", "shop", "."]);
    open.models.saw(Agent::Claude, "claude-opus-5-6[1m]");
    let offered = options(&open);
    let labels: Vec<_> = offered.folders.iter().map(|folder| folder.label.clone()).collect();
    assert_eq!(labels, ["shop/web", "shop", "."].map(|folder| crate::app::tilde(&work.0.join(folder))));
    assert!(offered.folders.iter().all(|folder| folder.id.len() == 16 && !folder.id.contains('/')));
    let programs: Vec<_> = offered.programs.iter().map(|program| program.program.as_str()).collect();
    assert_eq!(programs, ["shell", "claude", "codex"]);
    assert_eq!(offered.programs[0], SessionProgram { program: "shell".into(), ..SessionProgram::default() });
    assert_eq!(offered.programs[1].models, [SessionModel { id: "claude-opus-5-6[1m]".into(), name: "Opus 5.6 (1M context)".into() }]);
    assert!(offered.programs[2].models.is_empty() && offered.programs[2].efforts == ["low", "medium", "high", "xhigh", "max"]);
}

#[test]
fn everything_that_is_offered_can_be_had() {
    let work = Work::new("all");
    let mut open = work.open(&["shop"]);
    open.models.saw(Agent::Claude, "claude-opus-5-6");
    open.models.saw(Agent::Codex, "gpt-6.2-sol");
    let offered = options(&open);
    for program in &offered.programs {
        let session = NewSession { folder: offered.folders[0].id.clone(), program: program.program.clone(), ..NewSession::default() };
        let models = program.models.iter().map(|model| NewSession { model: Some(model.id.clone()), ..session.clone() });
        let efforts = program.efforts.iter().map(|effort| NewSession { effort: Some(effort.clone()), ..session.clone() });
        let modes = program.modes.iter().map(|mode| NewSession { mode: Some(mode.clone()), ..session.clone() });
        for new in models.chain(efforts).chain(modes) {
            let line = wanted(&new, &open).unwrap().start.line;
            assert!(line.starts_with(&format!("{} ", program.program)), "{line}");
        }
    }
}

#[test]
fn a_session_is_what_was_chosen() {
    let work = Work::new("chosen");
    let (open, shop) = (work.open(&["shop"]), work.0.join("shop"));
    let start = |line: &str| Start { folder: shop.clone(), line: line.into() };
    assert_eq!(wanted(&new(&shop, "shell"), &open), Ok(Session { start: start(""), first: None }));
    let claude = NewSession { effort: some("high"), mode: some("plan"), prompt: some("Look\naround"), ..new(&shop, "claude") };
    let first = Some(First { agent: Agent::Claude, text: "Look\naround".into() });
    assert_eq!(wanted(&claude, &open), Ok(Session { start: start("claude --permission-mode plan --effort high"), first }));
    // The prompt is never in what the shell gets.
    for nothing in ["", "  \n", "\u{1b}\u{7}"] {
        let blank = NewSession { prompt: some(nothing), ..new(&shop, "codex") };
        assert_eq!(wanted(&blank, &open), Ok(Session { start: start("codex"), first: None }));
    }
}

#[test]
fn what_is_not_offered_is_refused() {
    let work = Work::new("refused");
    let (mut open, shop) = (work.open(&["shop"]), work.0.join("shop"));
    open.models.saw(Agent::Codex, "gpt-6.2-sol");
    let no = |new: NewSession| wanted(&new, &open).unwrap_err();
    let path = shop.display().to_string();
    for folder in [path.as_str(), "", "/", "..", &id(&work.0), &id(Path::new("/"))] {
        assert_eq!(no(NewSession { folder: folder.into(), ..new(&shop, "shell") }), NO_FOLDER, "{folder}");
    }
    for program in ["", "bash", "claude --resume", "Claude"] {
        assert_eq!(no(new(&shop, program)), NO_PROGRAM);
    }
    let claude = || new(&shop, "claude");
    assert_eq!(no(NewSession { model: some("gpt-6.2-sol"), ..claude() }), NO_MODEL, "it is one of the other");
    assert_eq!(no(NewSession { effort: some("ludicrous"), ..claude() }), NO_EFFORT);
    assert_eq!(no(NewSession { mode: some("never, read-only"), ..claude() }), NO_MODE);
    assert_eq!(no(NewSession { effort: some("high"), ..new(&shop, "shell") }), PLAIN);
    assert_eq!(no(NewSession { prompt: some("rm -rf ~"), ..new(&shop, "shell") }), NO_PROMPT);
    // It was there when it was offered.
    std::fs::remove_dir_all(&shop).unwrap();
    assert_eq!(no(claude()), NO_FOLDER);
}

#[test]
fn the_newest_models_are_remembered_first_and_not_too_many() {
    let mut models = Models::default();
    for id in ["a", "b", "b", "a"] {
        models.saw(Agent::Claude, id);
    }
    models.saw(Agent::Codex, "a");
    assert_eq!(models.of(Agent::Claude).collect::<Vec<_>>(), ["a", "b"]);
    (0..MODELS + 5).for_each(|n| models.saw(Agent::Claude, &n.to_string()));
    assert_eq!((models.of(Agent::Claude).count(), models.of(Agent::Claude).next(), models.of(Agent::Codex).count()), (MODELS, Some("24"), 1));
}

#[test]
fn the_app_gets_a_session_only_when_it_can_be_had() {
    let work = Work::new("link");
    let (open, shop) = (work.open(&["shop"]), work.0.join("shop"));
    let link = Link::new(move |event| {
        match event {
            Event::Open(reply) => drop(reply.try_send(open.clone())),
            Event::NewSession { window, session, reply, .. } => drop(reply.try_send(if window == 1 { Ok(session.start.line.len() as u64) } else { Err("this window is closed".into()) })),
            _ => panic!("nothing else is asked"),
        }
        true
    });
    assert_eq!(link.session_options_now().unwrap().folders.len(), 1);
    assert_eq!(link.start_session(&new(&shop, "claude")), Ok(6));
    assert_eq!(link.start_session(&NewSession { window: 2, ..new(&shop, "claude") }), Err("this window is closed".into()));
    assert_eq!(link.start_session(&new(&work.0, "claude")), Err(NO_FOLDER.into()));
    // Before a tab is opened for it.
    assert!(link.start_session(&NewSession { prompt: some("/"), ..new(&shop, "codex") }).unwrap_err().contains("no command in /"));
}
