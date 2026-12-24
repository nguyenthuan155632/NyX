use super::*;
use std::path::Path;

fn dir(d: &str) -> Base {
    Base::Dir(Some(d.into()))
}

#[test]
fn each_command_block_has_its_directory() {
    let mut b = Blocks::default();
    assert_eq!(b.base(5, None), Base::Current);
    b.sync(80, 0, |_| nyx_vt::SemanticMark::OutputStart, || (Vec::new(), 0));
    b.started(10, Some("/a".into()));
    b.ended(false);
    b.started(20, Some("/a".into()));
    b.ended(false);
    b.started(22, Some("/b".into()));
    // Output rows: the block they are in.
    assert_eq!(b.base(10, Some(true)), dir("/a"));
    assert_eq!(b.base(15, Some(true)), dir("/a"));
    assert_eq!(b.base(23, Some(true)), dir("/b"));
    assert_eq!(b.base(500, None), dir("/b"));
    // A prompt and what was typed at it: where that command ran.
    assert_eq!(b.base(19, Some(false)), dir("/a"));
    assert_eq!(b.base(21, Some(false)), dir("/b"));
    // Past the last command, or before any: the shell's directory now.
    assert_eq!(b.base(30, Some(false)), Base::Current);
    assert_eq!(b.base(3, Some(true)), Base::Current);
    // Rows gone from the scrollback take their blocks along, but not
    // the one the oldest row left is in.
    b.prune(15);
    assert_eq!(b.base(16, Some(true)), dir("/a"));
    b.prune(21);
    assert_eq!(b.base(21, Some(true)), dir("/a"));
    b.prune(25);
    assert_eq!(b.base(25, Some(true)), dir("/b"));
    assert_eq!(b.list.len(), 1);
}

#[test]
fn blocks_are_bounded() {
    let mut b = Blocks::default();
    for i in 0..MAX_BLOCKS as u64 * 2 {
        b.started(i * 3, Some(format!("/{i}").into()));
    }
    assert_eq!(b.list.len(), MAX_BLOCKS);
    assert_eq!(b.base(MAX_BLOCKS as u64 * 6 - 1, Some(true)), Base::Dir(Some(format!("/{}", MAX_BLOCKS * 2 - 1).into())));
}

#[test]
fn output_printed_while_a_remote_program_ran() {
    let mut b = Blocks::default();
    b.started(10, Some("/a".into()));
    b.ended(false);
    b.started(20, Some("/a".into()));
    b.saw_remote();
    assert_eq!(b.base(25, Some(true)), Base::Remote);
    b.ended(false);
    // Once it is done, a later command's output is local again.
    b.saw_remote();
    b.started(40, Some("/a".into()));
    assert_eq!(b.base(25, Some(true)), Base::Remote);
    assert_eq!(b.base(12, Some(true)), dir("/a"));
    assert_eq!(b.base(41, Some(true)), dir("/a"));
    // The prompt `ssh` was typed at is here.
    assert_eq!(b.base(19, Some(false)), dir("/a"));
}

#[test]
fn a_reflow_moves_the_blocks_with_their_marks() {
    use nyx_vt::SemanticMark::{CommandEnd, OutputStart, PromptStart};
    let mut b = Blocks::default();
    b.sync(80, 0, |_| OutputStart, || (Vec::new(), 0));
    b.started(10, Some("/a".into()));
    b.ended(false);
    b.started(30, Some("/none".into()));
    b.ended(false);
    b.started(31, Some("/b".into()));
    b.ended(false);
    b.started(40, Some("/c".into()));
    // The second command printed nothing: the next prompt's mark on its
    // row. The fourth printed one row without a newline: its end there.
    b.sync(80, 0, |r| match r { 30 => PromptStart, 40 => CommandEnd(Some(0)), _ => OutputStart }, || (Vec::new(), 0));
    // Narrower: the rows are at 14, 50 and 70 now; /b's output ended
    // without a newline on 65.
    b.sync(40, 0, |_| unreachable!(), || (vec![(14, OutputStart), (50, OutputStart), (65, CommandEnd(None)), (70, CommandEnd(Some(0)))], 80));
    assert_eq!(b.base(14, Some(true)), dir("/a"));
    assert_eq!(b.base(49, Some(true)), dir("/a"));
    assert_eq!(b.base(50, Some(true)), dir("/b"));
    assert_eq!(b.base(65, Some(true)), dir("/b"));
    assert_eq!(b.base(70, Some(true)), dir("/c"));
    assert_eq!(b.base(80, None), dir("/c"));
}

fn marks(list: &[(u64, nyx_vt::SemanticMark)]) -> impl Fn(u64) -> nyx_vt::SemanticMark + '_ {
    move |r| list.iter().find(|(at, _)| *at == r).map_or(nyx_vt::SemanticMark::None, |m| m.1)
}

#[test]
fn where_output_starts() {
    use nyx_vt::SemanticMark::{CommandEnd, InputStart, OutputStart, PromptStart};
    // Running, output since.
    assert_eq!(output_start(40, 0, false, marks(&[(9, PromptStart), (10, OutputStart)])), 10);
    // Running, nothing printed yet, its mark kept by the prompt's.
    assert_eq!(output_start(10, 0, false, marks(&[(9, PromptStart)])), 10);
    // Done in the same read: the next prompt's marks are passed first.
    assert_eq!(output_start(40, 0, true, marks(&[(9, PromptStart), (10, OutputStart), (40, PromptStart)])), 10);
    assert_eq!(
        output_start(41, 0, true, marks(&[(9, PromptStart), (10, OutputStart), (39, CommandEnd(Some(0))), (40, PromptStart), (41, InputStart)])),
        10
    );
    // Done without output: it owns no rows before the next prompt.
    assert_eq!(output_start(10, 0, true, marks(&[(9, PromptStart), (10, PromptStart)])), 10);
    // Nothing to go by.
    assert_eq!(output_start(10, 0, false, marks(&[])), 10);
}

#[test]
fn rows_in_output_and_at_prompts() {
    use nyx_vt::SemanticMark::{CommandEnd, OutputStart, PromptStart};
    let list = [(9, PromptStart), (10, OutputStart), (20, CommandEnd(Some(1))), (21, PromptStart)];
    assert_eq!(in_output(15, 0, marks(&list)), Some(true));
    // The last row of output, its end on it.
    assert_eq!(in_output(20, 0, marks(&list)), Some(true));
    assert_eq!(in_output(10, 0, marks(&list)), Some(true));
    assert_eq!(in_output(9, 0, marks(&list)), Some(false));
    assert_eq!(in_output(25, 0, marks(&list)), Some(false));
    assert_eq!(in_output(5, 0, marks(&list)), None);
    assert_eq!(in_output(15, 12, marks(&list)), None);
}

#[test]
fn a_path_resolves_where_its_command_ran() {
    let a = std::env::temp_dir().join(format!("nyx-paths-blocks-{}", std::process::id()));
    let mut term = nyx_vt::Terminal::new(40, 10, nyx_vt::Config::default());
    let mut blocks = Blocks::default();
    // `cargo build` in A.
    feed(&mut term, &mut blocks, &a, b"\x1b]133;A\x07$ \x1b]133;B\x07cargo build\r\n\x1b]133;C\x07");
    feed(&mut term, &mut blocks, &a, b"error at src/main.rs:12:5\r\n\x1b]133;D;101\x07");
    // `cd ../B`, all in one read.
    feed(&mut term, &mut blocks, &a, b"\x1b]133;A\x07$ \x1b]133;B\x07cd ../B\r\n\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
    term.advance(b"cat x");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Dir(Some(a.clone())));
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(0, 3)), Base::Dir(Some(a.clone())));
    // The prompt after the `cd`: the shell's directory now.
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(4, 3)), Base::Current);
    // A full-screen program draws on the other screen.
    term.advance(b"\x1b[?1049h");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Current);
}

fn osc(s: &str) -> String {
    format!("\x1b]133;{s}\x07")
}

/// A whole command at a prompt: prompt, command line, output, end.
fn command(cmd: &str, output: &[&str]) -> String {
    let mut s = format!("{}$ {}{cmd}\r\n{}", osc("A"), osc("B"), osc("C"));
    for l in output {
        s.push_str(l);
        s.push_str("\r\n");
    }
    s.push_str(&osc("D;0"));
    s
}

/// `bytes` read by `term` and its command marks handled as main.rs
/// does, the commands running in `cwd`, with a program on another
/// machine in front if `remote`.
fn feed_as(term: &mut nyx_vt::Terminal, blocks: &mut Blocks, cwd: &Path, remote: bool, bytes: &[u8]) {
    term.advance(bytes);
    let events: Vec<nyx_vt::Event> = term.drain_events().collect();
    let last_finish = events.iter().rposition(|e| matches!(e, nyx_vt::Event::CommandFinished { .. }));
    for (i, event) in events.into_iter().enumerate() {
        match event {
            nyx_vt::Event::CommandStarted { abs_row } => {
                if remote {
                    blocks.saw_remote();
                }
                command_started(blocks, term, Some(cwd.into()), abs_row, last_finish.is_some_and(|f| f > i));
                if remote {
                    blocks.saw_remote();
                }
            }
            nyx_vt::Event::CommandFinished { .. } => blocks.ended(remote),
            _ => {}
        }
    }
}

fn feed(term: &mut nyx_vt::Terminal, blocks: &mut Blocks, cwd: &Path, bytes: &[u8]) {
    feed_as(term, blocks, cwd, false, bytes);
}

fn text_at(term: &nyx_vt::Terminal, line: i32) -> String {
    let row: String = term.line_chars(nyx_vt::Point::new(line, 0)).unwrap().0.iter().map(|c| c.0).collect();
    row.trim_end().to_string()
}

#[test]
fn a_reflow_keeps_the_rows_of_a_block_whose_start_scrolled_away() {
    let cfg = nyx_vt::Config { scrollback: 10, ..Default::default() };
    let mut term = nyx_vt::Terminal::new(20, 5, cfg);
    let mut blocks = Blocks::default();
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    // `make` in /a prints 30 lines: its first rows leave the scrollback.
    feed(&mut term, &mut blocks, a, format!("{}$ {}make\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    for i in 0..30 {
        feed(&mut term, &mut blocks, a, format!("src/f{i}.rs\r\n").as_bytes());
    }
    feed(&mut term, &mut blocks, a, osc("D;0").as_bytes());
    // `ls` in /b.
    feed(&mut term, &mut blocks, b, format!("{}$ {}ls\r\n{}x\r\n", osc("A"), osc("B"), osc("C")).as_bytes());
    let top = nyx_vt::Point::new(-(term.history_len() as i32), 0);
    assert_eq!(base_at(&mut blocks, &term, top), dir("/a"), "before the resize");
    // Narrower: the text reflows.
    term.resize(16, 5);
    let top = nyx_vt::Point::new(-(term.history_len() as i32), 0);
    assert!(text_at(&term, top.line).starts_with("src/f"), "the top row is still make's output");
    assert_eq!(base_at(&mut blocks, &term, top), dir("/a"), "after the resize");
    let last = nyx_vt::Point::new(term.cursor().line as i32 - 1, 0);
    assert_eq!(text_at(&term, last.line), "x");
    assert_eq!(base_at(&mut blocks, &term, last), dir("/b"));
}

#[test]
fn blocks_opened_by_a_remote_shell_inside_ssh_are_remote() {
    let mut b = Blocks::default();
    b.started(10, Some("/a".into())); // ssh host
    b.saw_remote();
    b.started(12, Some("/a".into())); // the remote shell's `ls`: 133;C
    b.ended(true); // its 133;D, ssh still in front
    b.started(16, Some("/a".into())); // another remote command
    b.ended(true);
    b.ended(false); // ssh exits: the local shell's 133;D
    b.started(30, Some("/a".into()));
    b.ended(false);
    assert_eq!(b.base(11, Some(true)), Base::Remote);
    assert_eq!(b.base(14, Some(true)), Base::Remote, "the remote ls output");
    assert_eq!(b.base(17, Some(true)), Base::Remote);
    assert_eq!(b.base(31, Some(true)), dir("/a"), "local again");
}

#[test]
fn remote_shell_integration_through_ssh_on_a_terminal() {
    let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
    let mut blocks = Blocks::default();
    let a = Path::new("/a");
    feed_as(&mut term, &mut blocks, a, true, format!("{}$ {}ssh host\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed_as(&mut term, &mut blocks, a, true, b"Welcome\r\n");
    // The remote shell: prompt, `ls`, its output and end, all in one
    // read; a prompt mark with an end before any command, as some
    // integrations send.
    feed_as(&mut term, &mut blocks, a, true, format!("{}{}", osc("D"), command("ls", &["src/main.rs"])).as_bytes());
    feed_as(&mut term, &mut blocks, a, true, format!("{}$ {}exit\r\n{}logout\r\n", osc("A"), osc("B"), osc("C")).as_bytes());
    // ssh is done: the local shell's end and prompt, then `ls` here.
    feed(&mut term, &mut blocks, a, format!("{}{}", osc("D;0"), command("ls", &["main.rs"])).as_bytes());
    assert_eq!(text_at(&term, 3), "src/main.rs");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(3, 0)), Base::Remote);
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(5, 0)), Base::Remote, "logout");
    assert_eq!(text_at(&term, 7), "main.rs");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(7, 0)), dir("/a"));
}

#[test]
fn two_commands_in_one_read_each_start_on_their_own_row() {
    let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
    let mut blocks = Blocks::default();
    // `pwd` in /old, its start read before its end came.
    feed(&mut term, &mut blocks, Path::new("/old"), format!("{}$ {}pwd\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed(&mut term, &mut blocks, Path::new("/old"), format!("/old\r\n{}", osc("D;0")).as_bytes());
    // One read: `make` (in /new) and `ls`, both done, then the prompt.
    let batch = format!("{}{}{}$ {}", command("make", &["src/a.rs:1: error"]), command("ls", &["b.rs"]), osc("A"), osc("B"));
    feed(&mut term, &mut blocks, Path::new("/new"), batch.as_bytes());
    assert_eq!(text_at(&term, 3), "src/a.rs:1: error");
    let starts: Vec<u64> = blocks.list.iter().map(|b| b.start).collect();
    assert_eq!(starts, [1, 3, 5], "block starts");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(3, 0)), dir("/new"));
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/old"));
}

#[test]
fn the_last_output_row_without_a_newline_is_in_its_commands_dir() {
    let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
    let mut blocks = Blocks::default();
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    feed(&mut term, &mut blocks, a, format!("{}$ {}cat notes\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed(&mut term, &mut blocks, a, format!("first line\r\nsee src/a.rs{}", osc("D;0")).as_bytes());
    // zsh's PROMPT_SP moves to a new row; then `cd /b`.
    feed(&mut term, &mut blocks, b, format!("\r\n{}$ {}cd /b\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed(&mut term, &mut blocks, b, osc("D;0").as_bytes());
    feed(&mut term, &mut blocks, b, format!("{}$ {}", osc("A"), osc("B")).as_bytes());
    assert_eq!(text_at(&term, 2), "see src/a.rs");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"), "first output row");
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 0)), dir("/a"), "last output row");
}

#[test]
fn one_line_of_output_without_a_newline() {
    let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
    let mut blocks = Blocks::default();
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    feed(&mut term, &mut blocks, a, format!("{}$ {}printf x\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed(&mut term, &mut blocks, a, format!("src/a.rs:3{}", osc("D;0")).as_bytes());
    feed(&mut term, &mut blocks, b, format!("\r\n{}$ {}cd /b\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
    feed(&mut term, &mut blocks, b, osc("D;0").as_bytes());
    feed(&mut term, &mut blocks, b, format!("{}$ {}", osc("A"), osc("B")).as_bytes());
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"));
    // Still after a reflow.
    term.resize(30, 30);
    assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"));
}
