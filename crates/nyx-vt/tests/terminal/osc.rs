use super::*;

// ----- OSC --------------------------------------------------------------

#[test]
fn titles_and_icon_name() {
    let mut t = term(80, 24);
    assert_eq!(t.title(), None);
    feed(&mut t, "\x1b]0;zero\x07");
    assert_eq!(events(&mut t), vec![Event::Title("zero".into())]);
    feed(&mut t, "\x1b]2;two;with;semicolons\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("two;with;semicolons".into())]
    );
    assert_eq!(t.title(), Some("two;with;semicolons"));
    feed(&mut t, "\x1b]1;icon\x07");
    assert_eq!(events(&mut t), vec![Event::IconName("icon".into())]);
    assert_eq!(
        t.title(),
        Some("two;with;semicolons"),
        "OSC 1 leaves the title"
    );
    feed(&mut t, "\x1b]2;caf\u{e9} \u{1F600}\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("caf\u{e9} \u{1F600}".into())]
    );

    // An empty title resets it.
    feed(&mut t, "\x1b]2;\x07");
    assert_eq!(events(&mut t), vec![Event::ResetTitle]);
    assert_eq!(t.title(), None);
    feed(&mut t, "\x1b]0;\x1b\\");
    assert_eq!(events(&mut t), vec![Event::ResetTitle]);

    // RIS resets a set title.
    feed(&mut t, "\x1b]2;x\x07");
    events(&mut t);
    feed(&mut t, "\x1bc");
    assert!(events(&mut t).contains(&Event::ResetTitle));
    assert_eq!(t.title(), None);
}

#[test]
fn title_stack() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b]2;one\x07\x1b[22t\x1b]2;two\x07");
    events(&mut t);
    feed(&mut t, "\x1b[23t");
    assert_eq!(events(&mut t), vec![Event::Title("one".into())]);
    assert_eq!(t.title(), Some("one"));
    // Popping an empty stack does nothing.
    feed(&mut t, "\x1b[23t");
    assert!(events(&mut t).is_empty());
    assert_eq!(t.title(), Some("one"));

    // A title pushed while unset pops back to "no title".
    let mut t = term(80, 24);
    feed(&mut t, "\x1b[22;0t\x1b]2;temp\x07\x1b[23;0t");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("temp".into()), Event::ResetTitle]
    );
    assert_eq!(t.title(), None);

    // Nested pushes pop in reverse order.
    feed(
        &mut t,
        "\x1b]2;a\x07\x1b[22t\x1b]2;b\x07\x1b[22t\x1b]2;c\x07",
    );
    events(&mut t);
    feed(&mut t, "\x1b[23t\x1b[23t");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("b".into()), Event::Title("a".into())]
    );
}

#[test]
fn title_stack_is_bounded() {
    // A pushed title is stored cut to a few KiB, on a character boundary.
    let mut t = term(80, 24);
    let long = "\u{e9}".repeat(100_000);
    feed(
        &mut t,
        &format!("\x1b]2;{long}\x07\x1b[22t\x1b]2;x\x07\x1b[23t"),
    );
    let popped = t.title().expect("title restored");
    assert!(popped.len() <= 4096, "{}", popped.len());
    assert!(!popped.is_empty());
    assert!(popped.chars().all(|c| c == '\u{e9}'));

    // Only the most recent pushes are kept.
    let mut t = term(80, 24);
    for i in 0..20 {
        feed(&mut t, &format!("\x1b]2;t{i}\x07\x1b[22t"));
    }
    events(&mut t);
    for _ in 0..20 {
        feed(&mut t, "\x1b[23t");
    }
    let popped: Vec<Event> = events(&mut t);
    assert_eq!(popped.len(), 10);
    assert_eq!(popped[0], Event::Title("t19".into()));
    assert_eq!(popped[9], Event::Title("t10".into()));
}

#[test]
fn osc7_working_directory() {
    let mut t = term(80, 24);
    feed(
        &mut t,
        "\x1b]7;file://host.example/home/me/my%20dir%2Fx\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![Event::CwdChanged("/home/me/my dir/x".into())]
    );
    assert_eq!(t.cwd(), Some("/home/me/my dir/x"));
    feed(&mut t, "\x1b]7;file:///tmp/%e2%9c%93\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::CwdChanged("/tmp/\u{2713}".into())]
    );
    // A bare path is accepted too.
    feed(&mut t, "\x1b]7;/srv\x07");
    assert_eq!(t.cwd(), Some("/srv"));
    events(&mut t);
    // A URL without a path, or another scheme, is ignored.
    feed(
        &mut t,
        "\x1b]7;file://host\x07\x1b]7;http://x/y\x07\x1b]7;\x07",
    );
    assert!(events(&mut t).is_empty());
    assert_eq!(t.cwd(), Some("/srv"));
    // A broken escape is kept literally.
    feed(&mut t, "\x1b]7;file:///a%zzb%4\x07");
    assert_eq!(t.cwd(), Some("/a%zzb%4"));
    // iTerm2's CurrentDir.
    events(&mut t);
    feed(&mut t, "\x1b]1337;CurrentDir=/var/log\x07");
    assert_eq!(events(&mut t), vec![Event::CwdChanged("/var/log".into())]);
    assert_eq!(t.cwd(), Some("/var/log"));
}

#[test]
fn osc8_hyperlinks() {
    let mut t = term(20, 3);
    feed(
        &mut t,
        "ab\x1b]8;id=x;http://e.com/\x07link\x1b]8;;\x07 after",
    );
    for col in 0..12 {
        let link = t
            .cell_extra(Point::new(0, col))
            .and_then(|e| e.hyperlink.clone());
        if (2..6).contains(&col) {
            let link = link.expect("linked cell");
            assert_eq!(link.uri, "http://e.com/");
            assert_eq!(link.id.as_deref(), Some("x"));
        } else {
            assert!(link.is_none(), "col {col} must not be linked");
        }
    }
    // Without an id; the link survives a line wrap.
    feed(
        &mut t,
        "\r\n\x1b]8;;https://w/\x1b\\0123456789012345678901\x1b]8;;\x1b\\",
    );
    let l = t
        .cell_extra(Point::new(2, 1))
        .unwrap()
        .hyperlink
        .clone()
        .unwrap();
    assert_eq!(l.uri, "https://w/");
    assert_eq!(l.id, None);
    assert!(
        t.cell_extra(Point::new(2, 2))
            .and_then(|e| e.hyperlink.clone())
            .is_none()
    );
}

#[test]
fn osc133_semantic_marks() {
    let mut t = term(20, 6);
    feed(
        &mut t,
        "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::CommandStarted { abs_row: 1 },
            Event::CommandFinished { exit: Some(0) }
        ]
    );
    assert_eq!(
        t.semantic_marks(),
        vec![
            (0, SemanticMark::PromptStart),
            (1, SemanticMark::OutputStart),
            (2, SemanticMark::CommandEnd(Some(0))),
        ]
    );
    assert_eq!(t.row(0).unwrap().mark(), SemanticMark::PromptStart);
    // A prompt start replaces another mark on the same row.
    feed(&mut t, "\x1b]133;A\x1b\\");
    assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    feed(
        &mut t,
        "\r\n\x1b]133;D\x07\r\n\x1b]133;D;-2\x07\r\n\x1b]133;D;abc\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::CommandFinished { exit: None },
            Event::CommandFinished { exit: Some(-2) },
            Event::CommandFinished { exit: None },
        ]
    );
    assert_eq!(t.row(4).unwrap().mark(), SemanticMark::CommandEnd(Some(-2)));
    // Marks scroll into history with their rows.
    feed(&mut t, "\r\n\n\n");
    let marks = t.semantic_marks();
    assert_eq!(marks[0], (-3, SemanticMark::PromptStart));
    assert_eq!(marks.len(), 6);
    // Unknown kinds are ignored.
    feed(&mut t, "\x1b]133;Z\x07");
    assert_eq!(t.semantic_marks().len(), 6);
}

#[test]
fn osc133_command_start_tells_its_absolute_row() {
    let mut t = term(20, 3);
    // Two whole commands in one read, the second once rows scrolled off.
    feed(
        &mut t,
        "\x1b]133;C\x07a\r\nb\r\n\x1b]133;D;0\x07\r\nc\r\n\x1b]133;C\x07d\r\n",
    );
    let starts: Vec<u64> = events(&mut t)
        .into_iter()
        .filter_map(|e| match e {
            Event::CommandStarted { abs_row } => Some(abs_row),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [0, 4]);
    assert_eq!(t.abs_line(t.cursor().line as i32), 5);
}

/// A mark on a later row of a wrapped line survives a reflow: it goes to
/// the row that now holds the start of the row it was on, or to the line's
/// first row when that is where the text before it now fits.
#[test]
fn osc133_mark_on_a_wrapped_row_survives_reflow() {
    let mut t = term(4, 3);
    feed(&mut t, "abcde\x1b]133;B\x07fgh");
    assert_eq!(t.semantic_marks(), vec![(1, SemanticMark::InputStart)]);
    t.resize(2, 3);
    // "abcdefgh" in rows "ab" "cd" "ef" "gh": "efgh" starts on "ef".
    let marks = t.semantic_marks();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0].1, SemanticMark::InputStart);
    let row = t.row(marks[0].0).unwrap();
    assert_eq!(row.cells()[0].ch, 'e');

    let mut t = term(4, 3);
    feed(&mut t, "abcde\x1b]133;B\x07f");
    t.resize(8, 3);
    assert_eq!(t.semantic_marks(), vec![(0, SemanticMark::InputStart)]);

    // A line with marks on both its rows keeps both when they stay apart
    // (a prompt the shell does not redraw, so it is rewrapped).
    let mut t = term(4, 3);
    feed(&mut t, "\x1b]133;A;redraw=0\x07abcde\x1b]133;B\x07fgh");
    t.resize(2, 4);
    let marks = t.semantic_marks();
    assert_eq!(marks.len(), 2, "{marks:?}");
    assert_eq!(marks[0].1, SemanticMark::PromptStart);
    assert_eq!(t.row(marks[0].0).unwrap().cells()[0].ch, 'a');
    assert_eq!(marks[1].1, SemanticMark::InputStart);
    assert_eq!(t.row(marks[1].0).unwrap().cells()[0].ch, 'e');
}

/// A command without output leaves its output start and its end on the
/// same row, where the next prompt goes: the end is what the row keeps.
#[test]
fn osc133_command_end_replaces_an_empty_output() {
    let mut t = term(20, 6);
    feed(&mut t, "\x1b]133;D;0\x07$ true\r\n\x1b]133;C\x07\x1b]133;D;0\x07$ ");
    assert_eq!(
        t.semantic_marks(),
        vec![(0, SemanticMark::CommandEnd(Some(0))), (1, SemanticMark::CommandEnd(Some(0)))]
    );
    // Neither replaces a prompt start, and a second end keeps the first.
    feed(&mut t, "\r\n\x1b]133;A\x07\x1b]133;D;1\x07\r\n\x1b]133;D;2\x07\x1b]133;D;3\x07");
    assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    assert_eq!(t.row(3).unwrap().mark(), SemanticMark::CommandEnd(Some(2)));
    // An output start does not replace an end.
    feed(&mut t, "\x1b]133;C\x07");
    assert_eq!(t.row(3).unwrap().mark(), SemanticMark::CommandEnd(Some(2)));
}

#[test]
fn user_vars() {
    let mut t = term(20, 4);
    // "hi there" and an empty value (clear), BEL and ST terminated.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=aGkgdGhlcmU=\x07\x1b]1337;SetUserVar=b=\x1b\\",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::UserVar {
                name: "a".into(),
                value: "hi there".into()
            },
            Event::UserVar {
                name: "b".into(),
                value: String::new()
            },
        ]
    );
    // The newest value of a name replaces a pending one.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=MQ==\x07\x1b]1337;SetUserVar=a=Mg==\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![Event::UserVar {
            name: "a".into(),
            value: "2".into()
        }]
    );
    // Bad base64, not UTF-8, no value, no name: ignored, and printed nothing.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=!!\x07\x1b]1337;SetUserVar=a=/w==\x07\
         \x1b]1337;SetUserVar=a\x07\x1b]1337;SetUserVar==aGk=\x07",
    );
    assert_eq!(events(&mut t), vec![]);
    assert_eq!(t.cursor().col, 0);
    // Too long a name or value.
    let name = "n".repeat(nyx_vt::USER_VAR_NAME_MAX + 1);
    feed(&mut t, &format!("\x1b]1337;SetUserVar={name}=aGk=\x07"));
    let value = nyx_vt::base64::encode(&vec![b'x'; nyx_vt::USER_VAR_VALUE_MAX + 1]);
    feed(&mut t, &format!("\x1b]1337;SetUserVar=a={value}\x07"));
    assert_eq!(events(&mut t), vec![]);
    let value = nyx_vt::base64::encode(&vec![b'x'; nyx_vt::USER_VAR_VALUE_MAX]);
    feed(&mut t, &format!("\x1b]1337;SetUserVar=a={value}\x07"));
    assert_eq!(events(&mut t).len(), 1);
}

/// Which lines the editor shows is read with its rows, and never outlives it.
#[test]
fn the_view_of_the_editor() {
    let tell = |view: &str| format!("\x1b]1337;SetUserVar={}={}\x07", nyx_vt::EDITOR_VIEW_VAR, nyx_vt::base64::encode(view.as_bytes()));
    let mut t = term(20, 4);
    // Said by a program that is no editor.
    feed(&mut t, &tell("no editor"));
    assert_eq!(t.editor_view(), None);
    feed(&mut t, "\x1b[?1049h\x1b[?5522h");
    assert_eq!(t.editor_view(), None);
    events(&mut t);
    feed(&mut t, &tell("one"));
    feed(&mut t, &tell("two"));
    assert_eq!(t.editor_view(), Some("two"));
    assert_eq!(events(&mut t), vec![], "it is no event");
    // One that cannot be read leaves nothing of the last.
    for wrong in [format!("\x1b]1337;SetUserVar={}=!!\x07", nyx_vt::EDITOR_VIEW_VAR), tell(&"x".repeat(nyx_vt::USER_VAR_VALUE_MAX + 1)), tell(&"x".repeat(2 * nyx_vt::USER_VAR_VALUE_MAX))] {
        feed(&mut t, &tell("three"));
        feed(&mut t, &wrong);
        assert_eq!(t.editor_view(), None);
    }
    // However it ends, and for the next one.
    for end in ["\x1b[?5522l", "\x1b[?1049l", "\x1b[!p", "\x1b]133;D;137\x07", "\x1bc"] {
        feed(&mut t, &format!("\x1b[?1049h\x1b[?5522h{}", tell("four")));
        assert_eq!(t.editor_view(), Some("four"));
        feed(&mut t, end);
        assert_eq!(t.editor_view(), None, "{end:?}");
        feed(&mut t, "\x1b[?1049h\x1b[?5522h");
        assert_eq!(t.editor_view(), None, "{end:?}");
    }
}

#[test]
fn notifications() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b]9;build done\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::Notification {
            title: String::new(),
            body: "build done".into()
        }]
    );
    // ConEmu progress reports are not notifications.
    feed(&mut t, "\x1b]9;4;1;50\x07");
    assert!(events(&mut t).is_empty());
    feed(&mut t, "\x1b]777;notify;Title;Body; with semicolon\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::Notification {
            title: "Title".into(),
            body: "Body; with semicolon".into()
        }]
    );
    feed(&mut t, "\x1b]777;other;x;y\x07");
    assert!(events(&mut t).is_empty());
}

#[test]
fn a_program_says_what_it_does() {
    let mut t = term(10, 2);
    feed(&mut t, "\x1b]7501;state=working:app=codex\x07");
    assert_eq!(events(&mut t), [Event::ProgramStatus("state=working:app=codex".into())]);
    // The newest is the one that counts.
    feed(&mut t, "\x1b]7501;state=blocked:kind=permission:app=codex\x1b\\\x1b]7501;state=done:app=codex\x1b\\");
    assert_eq!(events(&mut t), [Event::ProgramStatus("state=done:app=codex".into())]);
    feed(&mut t, "\x1b]7501\x07\x1b]7501;\x07");
    feed(&mut t, &format!("\x1b]7501;{}\x07", "x".repeat(nyx_vt::PROGRAM_STATUS_MAX + 1)));
    assert_eq!(events(&mut t), []);
    feed(&mut t, &format!("\x1b]7501;{}\x07", "x".repeat(nyx_vt::PROGRAM_STATUS_MAX)));
    assert_eq!(events(&mut t).len(), 1);
}

#[test]
fn osc_cancelled_and_unknown() {
    let mut t = term(20, 3);
    feed(&mut t, "\x1b]2;foo\x18bar");
    assert!(events(&mut t).is_empty());
    assert_eq!(t.title(), None);
    assert_eq!(text(&t, 0), "bar");
    feed(&mut t, "\x1b]2;foo\x1abaz");
    assert!(events(&mut t).is_empty());
    // An OSC whose ESC is not followed by `\` still ends there; the
    // following escape sequence is carried out.
    feed(&mut t, "\r\x1b]2;t\x1b[2Cz");
    assert_eq!(events(&mut t), vec![Event::Title("t".into())]);
    assert_eq!(cursor(&t), (3, 0));

    let before = screen(&t);
    let cur = cursor(&t);
    feed(
        &mut t,
        "\x1b]5555;x\x07\x1b]abc;def\x07\x1b];\x07\x1b]\x07\x1b]99999999999999;x\x1b\\",
    );
    assert!(events(&mut t).is_empty());
    assert!(!t.has_replies());
    assert_eq!(screen(&t), before);
    assert_eq!(cursor(&t), cur);
}

#[test]
fn bell_event() {
    let mut t = term(10, 2);
    feed(&mut t, "a\x07b\x07");
    assert_eq!(events(&mut t), vec![Event::Bell, Event::Bell]);
    assert_eq!(text(&t, 0), "ab");
    // BEL ends an OSC instead of ringing.
    feed(&mut t, "\x1b]2;x\x07");
    assert_eq!(events(&mut t), vec![Event::Title("x".into())]);
}
