use std::collections::HashSet;

use super::*;

#[test]
fn every_command_that_is_built_in_can_be_typed_and_is_there_once() {
    for agent in [Agent::Claude, Agent::Codex] {
        let mut names = HashSet::new();
        for command in builtin(agent) {
            assert!(command.aliases.iter().chain([&command.name]).all(|name| is_name(name) && names.insert(*name)), "{}", command.name);
            assert!(!command.about.is_empty() && command.about.chars().count() <= 120 && !command.about.ends_with('.'), "{}", command.name);
        }
        assert!(["model", "compact", "resume", "clear"].iter().all(|name| names.contains(name)));
    }
    let menu = |name: &str| builtin(Agent::Claude).iter().find(|command| command.name == name).unwrap().menu;
    assert!(["model", "config", "resume", "permissions", "mcp", "memory"].iter().all(|name| menu(name)));
    assert!(["compact", "clear", "context", "agents"].iter().all(|name| !menu(name)));
}

#[test]
fn a_command_is_told_from_a_path_and_from_a_text() {
    assert_eq!(called("/compact"), Some(("compact", "")));
    assert_eq!(called("  /team:hello  one\ntwo "), Some(("team:hello", "one\ntwo ")));
    assert_eq!(called("/đọc x"), Some(("đọc", "x")));
    for text in ["", "/", "/ x", "/tmp/a.txt is broken", "compact", "a /compact", "//", "/-rf", "/a\u{202e}b", "/a\u{1b}[A", "/a;b"] {
        assert_eq!(called(text), None, "{text:?}");
    }
    assert!(is_name(&"n".repeat(LONGEST)) && !is_name(&"n".repeat(LONGEST + 1)));
}

/// Tried with Claude Code 2.1.358: Return on `/hel` opens the help.
#[test]
fn a_part_of_a_name_is_known_for_the_command_that_it_would_run() {
    let known = ["code-review", "claude-api", "clear", "reset", "compact", "add-dir", "he", "help", "team:hello"];
    let is = |name: &str| mistaken(name, known.iter().copied());
    assert_eq!((is("cl"), is("comp"), is("CLEA"), is("adddir")), (Some("clear"), Some("compact"), Some("clear"), Some("add-dir")));
    assert_eq!((is("dir"), is("rev")), (Some("add-dir"), Some("code-review")), "a word within");
    assert_eq!((is("he"), is("clear"), is("zzz"), is("clearly")), (None, None, None, None));
    assert_eq!((is("hello"), is("hell")), (None, Some("team:hello")));
}

#[test]
fn a_skill_is_told_from_what_else_has_a_dollar() {
    assert!(["tidy-up", "kit:tidy-up", "2fa", "Tidy_up"].iter().all(|name| is_skill(name)));
    assert!(["", "5", "HOME", "home", "has space", "a.b", "-x", "đọc", "a/b"].iter().all(|name| !is_skill(name)));
    let known = ["tidy-up", "tidy-up-all", "home-work", "kit:look"];
    let is = |text: &str| part_of_skill(text, known.iter().copied());
    assert_eq!((is("$tid"), is(" $up\n"), is("$Tidy-up"), is("$kit")), (Some("tidy-up"), Some("tidy-up"), Some("tidy-up"), Some("kit:look")));
    assert_eq!(is("$look"), Some("kit:look"), "only the whole name calls it");
    for text in ["$tidy-up", "$kit:look", "$", "$5", "$HOME", "$zzz", "$tid it", "$5 is the price", "tid", "/tid", "a $tid"] {
        assert_eq!(is(text), None, "{text:?}");
    }
}

/// Tried with Codex 0.180.0: Return after `$tidy-up` takes it from the menu, and sends nothing.
#[test]
fn it_is_known_when_the_menu_of_skills_is_open() {
    assert!(["$", "$tid", "$tidy-up", "Please\n$tidy-up", "a $HOME"].iter().all(|text| ends_in_skill(text)));
    assert!(["", "$tidy-up ", "$tidy-up it", "5$", "a$b", "$tidy-up\n"].iter().all(|text| !ends_in_skill(text)));
}

#[test]
fn the_front_of_a_file_is_read_in_the_forms_that_people_write() {
    let of = |lines: &str| Front::of(&format!("---\n{lines}\n---\nThe body: of it\ndescription: not this\n"));
    let about = |lines: &str| of(lines).description;
    assert_eq!(about("description: Say it back").as_deref(), Some("Say it back"));
    assert_eq!(about("description: \"Quoted: \\\"yes\\\"\\n\" # why").as_deref(), Some("Quoted: \"yes\" "));
    assert_eq!(about("description: 'It''s' ").as_deref(), Some("It's"));
    assert_eq!(about("description: Fix C# code # a remark").as_deref(), Some("Fix C# code"));
    assert_eq!(about("description: >-\n  Folded\n  over lines\n\nname: x").as_deref(), Some("Folded over lines"));
    assert_eq!(about("description: |\n\tOne\n\tdescription: two").as_deref(), Some("One description: two"));
    assert_eq!(about("description: Goes on\n  in the next").as_deref(), Some("Goes on in the next"));
    assert_eq!(about("metadata:\n  description: of something else"), None);
    assert!(["description:", "description: \"open", "description: '", "description: \"\"", "x"].iter().all(|lines| about(lines).is_none()));
    assert_eq!(of("name: tidy-up\ndescription: A").name.as_deref(), Some("tidy-up"));
    let all = of("description: A\nargument-hint: [word] [other]\nuser-invocable: False\r");
    assert_eq!((all.argument_hint.as_deref(), all.hidden), (Some("[word] [other]"), true));
}

#[test]
fn nothing_of_the_body_is_taken_for_the_front() {
    for text in ["", "description: x", "\n---\ndescription: x\n---\n", "---\ndescription: x\nand no end", "--- \ndescription"] {
        assert_eq!(Front::of(text), Front::default(), "{text:?}");
    }
    assert_eq!(Front::of("\u{feff}---\r\ndescription: x\r\n---\r\nbody").description.as_deref(), Some("x"));
}
