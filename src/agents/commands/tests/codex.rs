//! The skills of Codex.

use super::*;

const TIDY: &str = "---\ndescription: Tidy\n---\nSECRET";

/// In `home` of `temp`, with its folder in `home/.codex`.
fn place(temp: &Temp, cwd: &str) -> Place {
    Place { agent: Agent::Codex, cwd: Some(temp.0.join(cwd)), config: Some(temp.0.join("home/.codex")), home: Some(temp.0.join("home")) }
}

/// Each with what it says of itself. Without those for everybody at the Mac of the test.
fn skills(temp: &Temp, cwd: &str) -> Vec<String> {
    let all = own(&Commands::read(&place(temp, cwd)));
    all.iter().map(|line| line.strip_prefix("Skill $").unwrap_or_else(|| panic!("{line}")).to_string()).collect()
}

#[test]
fn skills_are_found_where_codex_looks_for_them() {
    let temp = Temp::new();
    for at in ["home/.codex/skills/one", "home/.agents/skills/two", "shop/.agents/skills/three", "shop/.codex/skills/four", "shop/web/.agents/skills/five", "home/.codex/skills/.system/six"] {
        temp.write(&format!("{at}/SKILL.md"), TIDY);
    }
    for at in [".agents/skills/above", "shop/.claude/skills/other", "home/.codex/skills/.hidden", "home/.codex/skills/.system/match-settings-to-the-task"] {
        temp.write(&format!("{at}/SKILL.md"), TIDY);
    }
    assert_eq!(skills(&temp, "shop/web/src"), ["five Tidy", "four Tidy", "one Tidy", "six Tidy", "three Tidy", "two Tidy"]);
    assert_eq!(skills(&temp, "shop"), ["four Tidy", "one Tidy", "six Tidy", "three Tidy", "two Tidy"]);
    // And its commands as before. Claude Code has none of these.
    let all = Commands::read(&place(&temp, "shop"));
    assert!(all.told().commands.iter().any(|command| command.name == "/approve" && command.source == CommandSource::Builtin));
    assert!(!format!("{:?}", all.told()).contains("SECRET"));
    assert!(!temp.read("shop").told().commands.iter().any(|command| command.name.starts_with('$')));
}

#[test]
fn a_skill_has_the_name_that_its_file_gives_it() {
    let temp = Temp::new();
    temp.write("home/.codex/skills/folder/SKILL.md", "---\nname: renamed\ndescription: By its file\n---\n");
    temp.write("home/.codex/skills/a/b/c/d/e/deep/SKILL.md", TIDY);
    temp.write("home/.codex/skills/a/b/c/d/e/f/deeper/SKILL.md", TIDY);
    temp.write("home/.codex/skills/mute/SKILL.md", "---\nname: mute\n---\n");
    temp.write("home/.codex/skills/silent/SKILL.md", "---\ndescription: Also typed\nuser-invocable: false\n---\n");
    // Nothing that is typed calls these.
    for (at, name) in ["has space", "a.b", "home", "42"].iter().enumerate() {
        temp.write(&format!("home/.codex/skills/odd{at}/SKILL.md"), &format!("---\nname: {name}\ndescription: x\n---\n"));
    }
    temp.write("home/.codex/skills/long/SKILL.md", &format!("---\nname: {}\ndescription: x\n---\n", "n".repeat(65)));
    temp.write("home/.agents/skills/twice/SKILL.md", "---\ndescription: of the person\n---\n");
    temp.write("shop/.agents/skills/twice/SKILL.md", "---\ndescription: of the project\n---\n");
    assert_eq!(skills(&temp, "shop"), ["deep Tidy", "renamed By its file", "silent Also typed", "twice of the project"]);
}

/// Each of these was given to Codex 0.180.0, which has the first ones in its own list, and not
/// the others.
#[test]
fn a_skill_that_codex_leaves_out_is_not_offered() {
    let temp = Temp::new();
    let long = "x".repeat(5000);
    let taken = [
        ("colon", "description: Use when: x", "Use when: x"),
        ("apostrophe", "description: Don't: do", "Don't: do"),
        ("flow", "description: A\nargument-hint: [word] [other]", "A"),
        ("handle", "description: A\ntags: [next,@x/y]", "A"),
        ("number", "description: 42", "42"),
        ("twice-other", "description: A\nx: 1\nx: 2", "A"),
        ("block", "description: >-\n  Use\n  when: x\nhint: a: b", "Use when: x"),
        ("anchor", "x: &a Same\ndescription: *a", "Same"),
        ("meta", "description: A\nmetadata:\n  short-description: a: b\n  other: [1]", "A"),
        ("escape", "description: \"\\u00e9t\\x61t\"", "état"),
    ];
    let left_out = [
        ("open-quote", "description: A\nlicense: \"open"),
        ("after-quote", "description: \"A\" and more"),
        ("no-key", "description: A\n\nand a line"),
        ("list", "description: [a, b]"),
        ("table", "description:\n  a: b"),
        ("list-name", "name: [a]\ndescription: A"),
        ("twice", "description: A\ndescription: B"),
        ("indent", "name: indent\n description: A"),
        ("open-list", "description: A\ntags:\n  - [a"),
        ("meta-text", "description: A\nmetadata: text"),
        ("meta-list", "description: A\nmetadata:\n  short-description: [a]"),
        ("null", "description: null"),
        ("unknown", "description: *a"),
        ("control", "description: A\u{1}"),
    ];
    for (name, front) in taken.iter().map(|(name, front, _)| (name, front)).chain(left_out.iter().map(|(name, front)| (name, front))) {
        temp.write(&format!("home/.codex/skills/{name}/SKILL.md"), &format!("---\n{front}\n---\n"));
    }
    temp.write("home/.codex/skills/long/SKILL.md", &format!("---\ndescription: {long}\n---\n"));
    std::fs::create_dir_all(temp.0.join("home/.codex/skills/latin")).unwrap();
    std::fs::write(temp.0.join("home/.codex/skills/latin/SKILL.md"), b"---\ndescription: A\n---\n\xe9").unwrap();
    // A letter that is cut where NyX stops to read.
    temp.write("home/.codex/skills/cut/SKILL.md", &format!("---\ndescription: A\n---\n{}", "é".repeat(40_000)));
    temp.write("home/.codex/skills/cut-too/SKILL.md", &format!("---\ndescription: A\n---\n-{}", "é".repeat(40_000)));
    let mut all: Vec<String> = taken.iter().map(|(name, _, about)| format!("{name} {about}")).chain(["cut A".into(), "cut-too A".into()]).collect();
    all.sort();
    let (long, told): (Vec<String>, Vec<String>) = skills(&temp, "shop").into_iter().partition(|line| line.starts_with("long "));
    assert_eq!((told, long.len()), (all, 1));
}

#[test]
fn of_a_skill_elsewhere_only_the_name_is_told() {
    let temp = Temp::new();
    temp.write("private/tool/SKILL.md", "---\nname: SECRET\ndescription: SECRET\n---\n");
    temp.link("private/tool", "home/.codex/skills/alias");
    temp.link("private/tool/SKILL.md", "home/.codex/skills/file/SKILL.md");
    temp.link("private", "shop/.agents/skills");
    temp.link("home/.codex/skills", "home/.codex/skills/again");
    // It is told by the one of both folders that may be read.
    temp.write("home/.codex/skills/real/SKILL.md", TIDY);
    temp.link("home/.codex/skills/real", "home/.agents/skills/real");
    assert_eq!(skills(&temp, "shop"), ["real Tidy", "tool"]);
}

#[test]
fn what_is_turned_off_is_not_offered() {
    let temp = Temp::new();
    for name in ["on", "by-name", "by-file", "again", ".system/bundled"] {
        temp.write(&format!("home/.codex/skills/{name}/SKILL.md"), TIDY);
    }
    let file = temp.0.join("home/.codex/skills/by-file/SKILL.md");
    let rule = |which: &str, on: bool| format!("[[skills.config]]\n{which}\nenabled = {on}\n");
    let rules = [rule("name = \"by-name\"", false), rule(&format!("path = {file:?}"), false), rule("name = \"again\"", false), rule("name = \"again\"", true)].concat();
    temp.write("home/.codex/config.toml", &rules);
    assert_eq!(skills(&temp, "shop"), ["again Tidy", "bundled Tidy", "on Tidy"]);
    temp.write("home/.codex/config.toml", &format!("{rules}[skills.bundled]\nenabled = false\n"));
    assert_eq!(skills(&temp, "shop"), ["again Tidy", "on Tidy"]);
    temp.write("home/.codex/config.toml", "[[");
    assert_eq!(skills(&temp, "shop").len(), 5);
}

#[test]
fn a_plugin_has_its_name_before_its_skills() {
    let temp = Temp::new();
    let plugin = |at: &str, manifest: &str, skill: &str| {
        temp.write(&format!("home/.codex/plugins/cache/shelf/{at}/.codex-plugin/plugin.json"), manifest);
        temp.write(&format!("home/.codex/plugins/cache/shelf/{at}/{skill}/SKILL.md"), TIDY);
    };
    plugin("kit/1.9.0", r#"{"name": "kit"}"#, "skills/old");
    plugin("kit/1.10.0", r#"{"name": "kit"}"#, "skills/look");
    plugin("odd/1.0.0", r#"{"name": "odd", "skills": ["./more", "./../../../out", "/out"]}"#, "more/go");
    plugin("off/1.0.0", r#"{"name": "off"}"#, "skills/go");
    plugin("unknown/1.0.0", r#"{"name": "unknown"}"#, "skills/go");
    plugin("broken/1.0.0", "{", "skills/go");
    temp.write("home/.codex/plugins/cache/shelf/out/x/SKILL.md", TIDY);
    let on = ["kit", "odd", "broken", "gone", "../kit"].map(|name| format!("[plugins.\"{name}@shelf\"]\nenabled = true\n")).concat();
    temp.write("home/.codex/config.toml", &format!("{on}[plugins.\"off@shelf\"]\nenabled = false\n"));
    assert_eq!(skills(&temp, "shop"), ["kit:look Tidy", "odd:go Tidy"]);
}

#[test]
fn there_is_an_end_to_the_skills_that_are_read() {
    let temp = Temp::new();
    let full = format!("---\ndescription: x\n---\n{}", "x".repeat(70_000));
    (0..300).for_each(|n| temp.write(&format!("home/.codex/skills/s{n:03}/SKILL.md"), &full));
    // What is in a skill does not hide the others.
    temp.write("home/.agents/skills/big/SKILL.md", TIDY);
    (0..3000).for_each(|n| temp.write(&format!("home/.agents/skills/big/files/{n}"), ""));
    let all = skills(&temp, "shop");
    assert_eq!(all.len(), 301);
    assert!(all.contains(&"s000 x".into()) && all.contains(&"s299".into()), "of the last only the name");
}

#[test]
fn a_part_of_the_name_of_a_skill_is_not_sent() {
    let temp = Temp::new();
    temp.write("home/.codex/skills/tidy-up/SKILL.md", TIDY);
    temp.write("home/.codex/skills/homework/SKILL.md", TIDY);
    let codex = Commands::read(&place(&temp, "shop"));
    assert_eq!(codex.refuses(" $tid ").unwrap(), "there is no skill $tid, but one such as $tidy-up: send the whole name");
    assert_eq!(codex.refuses("$\n").unwrap(), "there is no skill in $: send its whole name");
    for sent in ["$tidy-up", "$tidy-up the shop", "$tid the shop", "$5 is the price", "$5", "$HOME is wrong", "$HOME", "$zzz", "costs $", "use $tid"] {
        assert_eq!(codex.refuses(sent), None, "{sent}");
    }
    // To Claude Code it is a text.
    let claude = temp.read("shop");
    assert!(["$", "$tid"].iter().all(|text| claude.refuses(text).is_none()));
}

#[test]
fn the_menu_of_skills_is_closed_before_return() {
    let codex = |text: &str| in_parts(Agent::Codex, text);
    assert_eq!(codex("$tidy-up"), ("$tidy-up ".into(), None));
    assert_eq!(codex("Please\n$tidy-up"), ("Please\n$tidy-up ".into(), None));
    assert_eq!(codex("/review with $tidy-up"), ("/review with $tidy-up ".into(), None));
    assert_eq!(codex("/review one\n$tidy-up"), ("/review ".into(), Some("one\n$tidy-up ".into())));
    // It is found in a long text as well.
    for text in ["$tidy-up the shop".to_string(), format!("$tidy-up {}end", "word ".repeat(300)), "yes".into()] {
        assert_eq!(codex(&text), (text.clone(), None));
    }
    assert_eq!(in_parts(Agent::Claude, "$tidy-up"), ("$tidy-up".into(), None));
}
