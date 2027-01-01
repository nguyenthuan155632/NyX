use std::fs;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

mod codex;

/// A home folder and a project, gone when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("nyx-commands-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(dir.join("home")).unwrap();
        fs::create_dir_all(dir.join("shop/.git")).unwrap();
        fs::create_dir_all(dir.join("shop/web/src")).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn link(&self, to: &str, from: &str) {
        let from = self.0.join(from);
        fs::create_dir_all(from.parent().unwrap()).unwrap();
        symlink(self.0.join(to), from).unwrap();
    }

    fn place(&self, cwd: &str) -> Place {
        Place { agent: Agent::Claude, cwd: Some(self.0.join(cwd)), config: Some(self.0.join("home")), home: None }
    }

    fn read(&self, cwd: &str) -> Commands {
        Commands::read(&self.place(cwd))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Those that are not built in, each in a line.
fn own(commands: &Commands) -> Vec<String> {
    let own = commands.told().commands.into_iter().filter(|command| command.source != CommandSource::Builtin);
    own.map(|command| format!("{:?} {} {} {}", command.source, command.name, command.about.unwrap_or_default(), command.args.unwrap_or_default()).trim_end().to_string()).collect()
}

#[test]
fn commands_and_skills_are_named_by_their_folders() {
    let temp = Temp::new();
    temp.write("home/commands/standup.md", "---\ndescription: Sum up\nargument-hint: [day]\n---\nSECRET");
    temp.write("home/commands/db/pg/dump.md", "SECRET is the first line");
    temp.write("home/commands/notes.txt", "x");
    temp.write("home/commands/with space.md", "x");
    temp.write("home/commands/.hidden.md", "x");
    temp.write("home/skills/pdf/SKILL.md", "---\nname: other\ndescription: >\n  Reads\n  a PDF\n---\nSECRET");
    temp.write("home/skills/silent/SKILL.md", "---\nuser-invocable: false\n---\n");
    temp.write("home/skills/empty/README.md", "x");
    temp.write("shop/.claude/commands/deploy.md", "---\ndescription: Of the shop\n---\n");
    temp.write("shop/web/.claude/skills/ui/SKILL.md", "---\ndescription: Of the web\n---\n");
    temp.write(".claude/commands/outside.md", "x");
    let all = temp.read("shop/web/src");
    assert_eq!(own(&all), ["User /db:pg:dump", "Project /deploy Of the shop", "Skill /pdf Reads a PDF", "User /standup Sum up [day]", "Skill /ui Of the web"]);
    assert!(!format!("{:?}", all.told()).contains("SECRET"));
    // Those of the folders below come with whoever works there.
    assert_eq!(own(&temp.read("shop")).len(), 4);
    let compact = all.told().commands.into_iter().find(|command| command.name == "/compact").unwrap();
    assert_eq!((compact.source, compact.args.as_deref(), compact.opens), (CommandSource::Builtin, Some("[instructions]"), None));
}

#[test]
fn of_one_name_the_command_that_would_run_is_told() {
    let temp = Temp::new();
    temp.write("home/commands/a.md", "---\ndescription: of the person\n---\n");
    temp.write("shop/.claude/commands/a.md", "---\ndescription: of the project\n---\n");
    temp.write("shop/.claude/commands/context.md", "---\ndescription: instead\n---\n");
    let all = temp.read("shop");
    assert_eq!(own(&all), ["Project /a of the project", "Project /context instead"]);
    assert_eq!(all.told().commands.iter().filter(|command| command.name == "/context").count(), 1);
}

#[test]
fn nothing_is_read_through_a_link_that_leads_out() {
    let temp = Temp::new();
    temp.write("private/diary.md", "---\ndescription: SECRET\n---\n");
    temp.write("private/tool/SKILL.md", "---\ndescription: SECRET\n---\n");
    temp.link("private/diary.md", "shop/.claude/commands/diary.md");
    temp.link("private", "shop/.claude/commands/all");
    temp.link("private/tool", "home/skills/tool");
    temp.link("private/none", "home/skills/none");
    temp.write("home/skills/real/SKILL.md", "---\ndescription: Real\n---\n");
    temp.link("home/skills/real", "home/skills/alias");
    // Around in a circle.
    temp.link("shop/.claude/commands", "shop/.claude/commands/again");
    let all = temp.read("shop");
    let shown = own(&all);
    assert!(!format!("{shown:?}").contains("SECRET"));
    assert_eq!(shown, ["Skill /alias Real", "Project /diary", "Skill /real Real", "Skill /tool"]);

    // The folder itself is one of the person, and no project leads out of itself.
    let other = Temp::new();
    other.write("private/diary.md", "---\ndescription: SECRET\n---\n");
    other.link("private", "shop/.claude/commands");
    other.write("dotfiles/mine.md", "---\ndescription: Mine\n---\n");
    other.link("dotfiles", "home/commands");
    assert_eq!(own(&other.read("shop")), ["User /mine Mine"]);
}

#[test]
fn there_is_an_end_to_what_is_read() {
    let temp = Temp::new();
    let long = "x".repeat(70_000);
    temp.write("home/commands/late.md", &format!("---\nother: {long}\ndescription: too late\n---\n"));
    temp.write("home/commands/a/b/c/d/e/f/deep.md", "x");
    temp.write("home/commands/a/b/c/d/e/f/g/deeper.md", "x");
    assert_eq!(own(&temp.read("shop")), ["User /a:b:c:d:e:f:deep", "User /late"]);
    let fifo = std::ffi::CString::new(temp.0.join("home/commands/pipe.md").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    assert_eq!(own(&temp.read("shop")).len(), 2, "nothing waits for a pipe");
    let full = format!("---\ndescription: x\n---\n{long}");
    (0..700).for_each(|n| temp.write(&format!("shop/.claude/commands/c{n:03}.md"), &full));
    let all = temp.read("shop").told().commands;
    assert_eq!((all.len(), all.iter().filter(|command| command.source == CommandSource::Builtin).count()), (MAX_COMMANDS, known::builtin(Agent::Claude).len()));
    let said = |name: &str| all.iter().find(|command| command.name == name).unwrap().about.is_some();
    assert!(said("/c000") && said("/c200") && !said("/c300"), "nor to how much");
}

#[test]
fn a_plugin_counts_where_it_is_turned_on() {
    let temp = Temp::new();
    let at = |name: &str| temp.0.join("home/plugins/cache").join(name).display().to_string();
    for name in ["on", "off", "new", "far"] {
        temp.write(&format!("home/plugins/cache/{name}/commands/go.md"), "---\ndescription: Go\n---\n");
    }
    temp.write("home/plugins/cache/on/skills/look/SKILL.md", "---\ndescription: Look\n---\n");
    temp.write("elsewhere/commands/go.md", "---\ndescription: SECRET\n---\n");
    let plugins = serde_json::json!({"version": 2, "plugins": {
        "on@m": [{"scope": "user", "installPath": at("on")}],
        "off@m": [{"scope": "user", "installPath": at("off")}],
        "new@m": [{"scope": "project", "projectPath": temp.0.join("shop"), "installPath": at("new")}],
        "far@m": [{"scope": "project", "projectPath": temp.0.join("shopping"), "installPath": at("far")}],
        "out@m": [{"scope": "user", "installPath": temp.0.join("elsewhere")}],
        "a b@m": [{"scope": "user", "installPath": at("on")}],
        "odd@m": 7,
    }});
    temp.write("home/plugins/installed_plugins.json", &plugins.to_string());
    temp.write("home/settings.json", r#"{"enabledPlugins": {"on@m": true, "off@m": true, "far@m": true, "out@m": true, "a b@m": true, "odd@m": true}}"#);
    temp.write("shop/.claude/settings.json", r#"{"enabledPlugins": {"new@m": true, "off@m": false}}"#);
    assert_eq!(own(&temp.read("shop/web")), ["Plugin /new:go Go", "Plugin /on:go Go", "Plugin /on:look Look"]);
    temp.write("home/plugins/installed_plugins.json", "{");
    assert!(own(&temp.read("shop")).is_empty());
}

#[test]
fn a_part_of_a_name_is_not_sent() {
    let temp = Temp::new();
    temp.write("home/commands/team/hello.md", "x");
    temp.write("home/skills/silent/SKILL.md", "---\nuser-invocable: false\n---\n");
    let all = temp.read("shop");
    assert_eq!(all.refuses(" /compac ").unwrap(), "there is no command /compac, and the agent would run another for it, such as /compact: send the whole name");
    for sent in ["/compact", "/reset", "/team:hello", "/hello", "/silent", "/zzz", "/compac the text", "/tmp/a", "compac", "", "//", "/ and"] {
        assert_eq!(all.refuses(sent), None, "{sent}");
    }
    let codex = Commands::read(&Place { agent: Agent::Codex, ..temp.place("shop") });
    // It would run the first that it offers.
    for sent in ["/", " / ", "/\n"] {
        assert_eq!((all.refuses(sent), codex.refuses(sent)), (Some("there is no command in /: send its whole name".into()), all.refuses("/")), "{sent:?}");
    }
    assert!(codex.told().commands.iter().any(|command| command.name == "/approve"));
}

#[test]
fn a_long_command_goes_in_two_parts() {
    let long = "word ".repeat(60);
    assert_eq!(in_parts(Agent::Claude, &format!(" /team:hello {long}")), ("/team:hello ".into(), Some(long.clone())));
    assert_eq!(in_parts(Agent::Claude, "/fix one\ntwo"), ("/fix ".into(), Some("one\ntwo".into())));
    assert_eq!(in_parts(Agent::Claude, "  /compact keep names"), ("/compact keep names".into(), None));
    for text in [format!("/tmp/a.txt {long}"), long.clone(), " a\n/fix".into()] {
        assert_eq!(in_parts(Agent::Claude, &text), (text.clone(), None));
    }
}

#[test]
fn what_was_read_is_kept_for_a_moment() {
    let temp = Temp::new();
    let cache = Cache::default();
    let first = cache.of(temp.place("shop"));
    temp.write("home/commands/new.md", "x");
    assert!(Arc::ptr_eq(&first, &cache.of(temp.place("shop"))));
    assert_eq!(own(&cache.of(temp.place("shop/web"))), ["User /new"]);
}

#[test]
fn the_folder_of_an_agent_is_told_by_its_transcript() {
    assert_eq!(config_of(Agent::Claude, Path::new("/h/.claude-work/projects/-w-shop/a.jsonl")), Some("/h/.claude-work".into()));
    assert_eq!((config_of(Agent::Claude, Path::new("/h/other/x/a.jsonl")), config_of(Agent::Claude, Path::new("a.jsonl"))), (None, None));
    assert_eq!(config_of(Agent::Codex, Path::new("/h/.codex-work/sessions/2027/01/02/rollout-a.jsonl")), Some("/h/.codex-work".into()));
    assert_eq!(config_of(Agent::Codex, Path::new("/h/other/a.jsonl")), None);
}
