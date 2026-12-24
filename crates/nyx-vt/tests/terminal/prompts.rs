use super::*;

// ----- prompt on a width change -------------------------------------------

/// The first row of a two-row prompt as starship draws it: pills on the
/// left, a clock right-aligned so the row is exactly `cols` wide.
fn prompt_pills(cols: usize) -> String {
    let (left, right) = ("NyX ~/nyx main", "@ 10:49");
    format!("{left}{}\x1b[2m{right}\x1b[0m", " ".repeat(cols - left.len() - right.len()))
}

fn prompt_pills_text(cols: usize) -> String {
    let (left, right) = ("NyX ~/nyx main", "@ 10:49");
    format!("{left}{}{right}", " ".repeat(cols - left.len() - right.len()))
}

/// zsh drawing the prompt at `cols`: precmd's marks (`marks`), then the
/// prompt with its leading blank row, the pill row and "❯ ".
fn zsh_prompt(cols: usize, marks: &str) -> String {
    format!("{marks}\r\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m ", prompt_pills(cols))
}

/// zsh on SIGWINCH at that prompt, as captured from zsh 5.9 with starship:
/// back up the two rows the prompt took above the cursor when it drew it,
/// erase below and draw it again for `cols`, with the line typed so far.
fn zsh_redraw(cols: usize, typed: &str) -> String {
    format!("\r\r\x1b[A\x1b[A\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m {typed}", prompt_pills(cols))
}

const ZSH_MARKS: &str = "\x1b]133;D;0\x07\x1b]133;A\x07";

/// With the shell at a marked prompt, a width change clears the prompt and
/// keeps the cursor as many rows below its start as it was, so the shell's
/// redraw lands on the prompt's first row: the clock stays on the pill row
/// at the right edge, "❯" right below it, no blank rows are added and the
/// lines above are as they were. Several width changes before one redraw
/// (a window dragged) do the same.
#[test]
fn width_change_at_a_marked_prompt_leaves_one_clean_prompt() {
    let mut t = term(60, 8);
    feed(&mut t, "out 1\r\nout 2\r\n");
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "novelty");
    assert_eq!(screen(&t)[..5], ["out 1", "out 2", "", prompt_pills_text(60).as_str(), "❯ novelty"]);
    let check = |t: &Terminal, cols: usize| {
        let mut want = vec!["out 1".to_string(), "out 2".into(), String::new(), prompt_pills_text(cols), "❯ novelty".into()];
        want.resize(8, String::new());
        assert_eq!(screen(t), want, "at {cols} columns");
        assert_eq!(cursor(t), (9, 4), "at {cols} columns");
        assert_eq!(t.history_len(), 0, "at {cols} columns");
        assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    };
    for cols in [40, 70, 25, 60] {
        t.resize(cols, 8);
        // Cleared, the cursor two rows below the prompt's start.
        assert_eq!(screen(&t)[..3], ["out 1", "out 2", ""]);
        assert!(screen(&t)[3..].iter().all(String::is_empty), "{:?}", screen(&t));
        assert_eq!(cursor(&t), (0, 4));
        feed(&mut t, &zsh_redraw(cols, "novelty"));
        check(&t, cols);
    }
    // Quick changes in a row, one redraw at the end.
    t.resize(30, 8);
    t.resize(45, 8);
    t.resize(26, 8);
    t.resize(50, 8);
    feed(&mut t, &zsh_redraw(50, "novelty"));
    check(&t, 50);
}

/// The prompt at the top of an empty screen, and at the bottom of a full
/// one: no row of scrollback is lost and nothing scrolls.
#[test]
fn width_change_at_a_marked_prompt_at_the_top_or_bottom() {
    let mut t = term(60, 6);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    t.resize(40, 6);
    feed(&mut t, &zsh_redraw(40, ""));
    assert_eq!(screen(&t), ["", prompt_pills_text(40).as_str(), "❯", "", "", ""]);
    assert_eq!(cursor(&t), (2, 2));
    assert_eq!(t.history_len(), 0);

    let mut t = term(60, 6);
    for i in 0..20 {
        feed(&mut t, &format!("output line {i}\r\n"));
    }
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    let history = t.history_len();
    let before: Vec<String> = (-(history as i32)..3).map(|y| text(&t, y)).collect();
    for cols in [40, 80, 33] {
        t.resize(cols, 6);
        feed(&mut t, &zsh_redraw(cols, "ls"));
        assert_eq!(t.history_len(), history, "at {cols} columns");
        let after: Vec<String> = (-(history as i32)..3).map(|y| text(&t, y)).collect();
        assert_eq!(after, before, "at {cols} columns");
        assert_eq!(screen(&t)[3..], ["", prompt_pills_text(cols).as_str(), "❯ ls"]);
        assert_eq!(cursor(&t), (4, 5));
    }
}

/// Without a prompt start mark (no shell integration, or a shell that only
/// marks commands), with `redraw=0`, and while a command runs, rows are
/// rewrapped as before: the old prompt's clock goes to a row of its own.
#[test]
fn width_change_without_a_prompt_mark_rewraps_as_before() {
    for marks in ["", "\x1b]133;D;0\x07", "\x1b]133;A;redraw=0\x07"] {
        let mut t = term(60, 8);
        feed(&mut t, "out 1\r\n");
        feed(&mut t, &zsh_prompt(60, marks));
        feed(&mut t, "novelty");
        t.resize(40, 8);
        let pills = prompt_pills_text(60);
        assert_eq!(screen(&t)[..5], ["out 1", "", pills[..40].trim_end(), pills[40..].trim_end(), "❯ novelty"], "{marks:?}");
        assert_eq!(cursor(&t), (9, 4));
        // zsh's redraw backs up two rows, one too few: a blank row is left.
        feed(&mut t, &zsh_redraw(40, "novelty"));
        assert_eq!(screen(&t)[..5], ["out 1", "", "", prompt_pills_text(40).as_str(), "❯ novelty"], "{marks:?}");
    }

    // A command runs: its output start is the nearest mark, nothing is cleared.
    let mut t = term(60, 8);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "make\r\n\x1b]133;C\x07building\r\n");
    t.resize(40, 8);
    let pills = prompt_pills_text(60);
    // The prompt is finished: its clock stays at the right edge.
    assert_eq!(screen(&t)[..4], ["", prompt_pills_text(40).as_str(), "❯ make", "building"]);
    assert_eq!(cursor(&t), (0, 4));

    // A full-screen program on the alternate screen: the main screen is
    // rewrapped as before.
    let mut t = term(60, 8);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "\x1b[?1049h");
    t.resize(40, 8);
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(screen(&t)[..4], ["", pills[..40].trim_end(), pills[40..].trim_end(), "❯"]);
}

/// `redraw=last`: only the prompt's last line is cleared; the rows before
/// it are rewrapped.
#[test]
fn width_change_with_redraw_last_clears_only_the_last_line() {
    let mut t = term(20, 6);
    feed(&mut t, "\x1b]133;A;redraw=last\x07top line\r\n$ ");
    feed(&mut t, &"x".repeat(25));
    assert_eq!(screen(&t)[..3], ["top line", &format!("$ {}", "x".repeat(18)), "xxxxxxx"]);
    assert_eq!(cursor(&t), (7, 2));
    t.resize(10, 6);
    assert_eq!(screen(&t)[..3], ["top line", "", ""]);
    assert_eq!(cursor(&t), (0, 2));
    assert_eq!(t.row(0).unwrap().mark(), SemanticMark::PromptStart);
}

// ----- finished prompts on a width change ---------------------------------

/// starship's first prompt line: pills on coloured backgrounds, a fill of
/// default blanks and a dimmed right part ending at the last column (or one
/// blank between the parts when they do not fit side by side).
const PILLS_LEFT: &str = "\x1b[48;5;1m NyX \x1b[48;5;4m ~/workspaces/nyx \x1b[48;5;2m main \x1b[0m";
const PILLS_LEFT_TEXT: &str = " NyX  ~/workspaces/nyx  main ";
const PILLS_RIGHT: &str = "\x1b[2mtook 3s @ 14:21\x1b[0m";
const PILLS_RIGHT_TEXT: &str = "took 3s @ 14:21";

fn pill_gap(cols: usize) -> usize {
    let used = PILLS_LEFT_TEXT.len() + PILLS_RIGHT_TEXT.len();
    if used < cols { cols - used } else { 1 }
}

fn starship_pills(cols: usize) -> String {
    format!("{PILLS_LEFT}{}{PILLS_RIGHT}", " ".repeat(pill_gap(cols)))
}

/// The rows the pill line takes at `cols`, as `text` shows them.
fn starship_pills_rows(cols: usize) -> Vec<String> {
    let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(cols)));
    let chars: Vec<char> = line.chars().collect();
    chars
        .chunks(cols)
        .map(|c| c.iter().collect::<String>().trim_end().to_string())
        .collect()
}

/// precmd's marks, then the prompt as starship draws it with `add_newline`.
fn starship_prompt(cols: usize) -> String {
    format!("{ZSH_MARKS}\r\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m ", starship_pills(cols))
}

/// zsh's redraw of the prompt it is at, on SIGWINCH, after drawing it at
/// `drawn` columns: back up the rows it took above the cursor then.
fn starship_redraw(drawn: usize, cols: usize, typed: &str) -> String {
    let up = "\x1b[A".repeat(starship_pills_rows(drawn).len() + 1);
    format!("\r\r{up}\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m {typed}", starship_pills(cols))
}

/// Runs `cmd` at the prompt: Enter, preexec's mark, the output lines.
fn run_command(cmd: &str, output: usize) -> String {
    let mut s = format!("{cmd}\r\n\x1b]133;C\x07");
    for k in 0..output {
        s.push_str(&format!("{cmd} output {k}\r\n"));
    }
    s
}

/// Text of every row, history included, trailing blank rows dropped.
fn all_rows(t: &Terminal) -> Vec<String> {
    let mut rows: Vec<String> = (-(t.history_len() as i32)..t.lines() as i32)
        .map(|y| text(t, y))
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// Cells and wrap flags of every row, history included.
fn grid_snapshot(t: &Terminal) -> Vec<(Vec<nyx_vt::Cell>, bool)> {
    (-(t.history_len() as i32)..t.lines() as i32)
        .map(|y| {
            let row = t.row(y).unwrap();
            (row.cells().to_vec(), row.is_wrapped())
        })
        .collect()
}

const STARSHIP_COMMANDS: [(&str, usize); 4] = [("ls", 2), ("true", 0), ("make", 3), ("pwd", 1)];

/// Four finished prompts with their output, and the prompt the shell is at.
fn starship_session(cols: usize) -> Terminal {
    let mut t = term_with(cols, 10, |c| c.scrollback = 1000);
    for (cmd, output) in STARSHIP_COMMANDS {
        feed(&mut t, &starship_prompt(cols));
        feed(&mut t, &run_command(cmd, output));
    }
    feed(&mut t, &starship_prompt(cols));
    feed(&mut t, "vi");
    t
}

/// What the session shows at `cols` once the shell redrew its prompt.
fn starship_session_rows(cols: usize) -> Vec<String> {
    let mut want = Vec::new();
    let pills = starship_pills_rows(cols);
    for (cmd, output) in STARSHIP_COMMANDS {
        want.push(String::new());
        want.extend(pills.iter().cloned());
        want.push(format!("❯ {cmd}"));
        for k in 0..output {
            want.push(format!("{cmd} output {k}"));
        }
    }
    want.push(String::new());
    want.extend(pills);
    want.push("❯ vi".into());
    want
}

/// Finished prompts in scrollback and on the screen keep their right part
/// at the right edge as the width changes, with no row added or lost when
/// the parts fit side by side; too narrow for that, one blank stays between
/// them and the line wraps as usual. Styles are kept, and going back to the
/// first width gives the very same rows.
#[test]
fn width_change_keeps_finished_prompts_aligned_to_the_right_edge() {
    let mut t = starship_session(120);
    assert_eq!(all_rows(&t), starship_session_rows(120));
    assert!(t.history_len() > 0);
    let before = grid_snapshot(&t);
    let at = cursor(&t);
    let first_pills = t.row(-(t.history_len() as i32) + 1).unwrap().cells().to_vec();
    let (left, right) = (PILLS_LEFT_TEXT.len(), PILLS_RIGHT_TEXT.len());
    let mut drawn = 120;
    for widths in [&[80, 120][..], &[160, 120], &[40, 80, 160, 120]] {
        for &cols in widths {
            t.resize(cols, 10);
            feed(&mut t, &starship_redraw(drawn, cols, "vi"));
            drawn = cols;
            assert_eq!(all_rows(&t), starship_session_rows(cols), "at {cols} columns");
            assert_wide_consistent(&t);
            if left + 1 + right <= cols {
                // The oldest prompt, in scrollback: left part, blanks, right part.
                let cells = t.row(-(t.history_len() as i32) + 1).unwrap().cells();
                assert_eq!(cells[..left], first_pills[..left], "at {cols} columns");
                assert_eq!(cells[cols - right..], first_pills[120 - right..], "at {cols} columns");
                assert!(cells[left..cols - right].iter().all(|c| *c == nyx_vt::Cell::BLANK));
            }
        }
        if widths.len() == 2 {
            assert!(grid_snapshot(&t) == before, "after {widths:?}");
            assert_eq!(cursor(&t), at);
        }
    }
}

/// An empty command line (Enter, ^C) finishes the prompt too: the shell
/// sends only its next precmd's marks.
#[test]
fn width_change_keeps_a_prompt_left_by_an_empty_command_aligned() {
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &run_command("ls", 1));
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, "\r\n");
    feed(&mut t, &starship_prompt(120));
    t.resize(80, 10);
    feed(&mut t, &starship_redraw(120, 80, ""));
    let pills = &starship_pills_rows(80)[0];
    assert_eq!(screen(&t)[..9], ["", pills.as_str(), "❯ ls", "ls output 0", "", pills, "❯", "", pills]);
}

/// Output padded with blanks up to the last column is a command's, not a
/// prompt's: it rewraps as before. So do prompts without marks, and those
/// of a shell that sends no command start (its prompt's end is unknown).
#[test]
fn width_change_rewraps_padded_lines_that_are_no_finished_prompt() {
    let padded = format!("name{}size", " ".repeat(112));
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &format!("ls\r\n\x1b]133;C\x07{padded}\r\n"));
    feed(&mut t, &starship_prompt(120));
    t.resize(80, 10);
    let rows = screen(&t);
    assert_eq!(rows[3], padded[..80].trim_end());
    assert_eq!(rows[4], padded[80..]);

    let unmarked = |marks: &str| {
        let mut t = term(120, 10);
        for _ in 0..2 {
            feed(&mut t, &format!("{marks}\r\n{}\r\n❯ ls\r\nout\r\n", starship_pills(120)));
        }
        t.resize(80, 10);
        let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(120)));
        assert_eq!(all_rows(&t)[1..5], [line[..80].trim_end(), &line[80..], "❯ ls", "out"], "{marks:?}");
    };
    unmarked("");

    // A shell that marks its prompts but no command start: only the
    // prompt's first line is known, and it keeps its right part at the edge.
    let mut t = term(120, 10);
    for _ in 0..2 {
        feed(&mut t, &format!("\x1b]133;D;0\x07\x1b]133;A\x07\r\n{}\r\n❯ ls\r\n{padded}\r\n", starship_pills(120)));
    }
    t.resize(80, 10);
    assert_eq!(all_rows(&t)[1..5], [starship_pills_rows(80)[0].as_str(), "❯ ls", padded[..80].trim_end(), &padded[80..]]);
}

/// A shell that has run no command yet (a new one, Return on empty lines)
/// has sent no command start: its finished prompts are known all the same.
#[test]
fn width_change_keeps_the_prompts_of_a_shell_that_ran_nothing_aligned() {
    let mut t = term(120, 12);
    for _ in 0..3 {
        feed(&mut t, &starship_prompt(120));
        feed(&mut t, "\r\n");
    }
    feed(&mut t, &starship_prompt(120));
    // The prompt the shell is at is cleared for zsh to draw again; the
    // three above it are the terminal's to keep.
    let before = all_rows(&t)[..9].to_vec();
    for cols in [80, 160] {
        t.resize(cols, 12);
        let rows = all_rows(&t);
        let pills = starship_pills_rows(cols)[0].clone();
        let block = [String::new(), pills, "❯".to_string()];
        assert_eq!(rows[..9], [block.clone(), block.clone(), block].concat(), "{cols}");
    }
    t.resize(120, 12);
    assert_eq!(all_rows(&t)[..9], before);
}

/// The alternate screen is not reflowed: a full-screen program's rows are
/// cut as before, and its marks do not touch the main screen's prompts.
#[test]
fn width_change_leaves_the_alternate_screen_as_before() {
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &run_command("vim", 0));
    feed(&mut t, "\x1b[?1049h\x1b[H");
    feed(&mut t, &format!("\x1b]133;A\x07{}\r\n\x1b]133;C\x07", starship_pills(120)));
    t.resize(80, 10);
    let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(120)));
    assert_eq!(text(&t, 0), line[..80].trim_end());
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(screen(&t)[..3], ["", starship_pills_rows(80)[0].as_str(), "❯ vim"]);
}

/// Wide characters on both sides of the gap stay whole; going back to the
/// first width gives the same rows.
#[test]
fn width_change_keeps_wide_characters_next_to_the_gap() {
    let left = "\x1b[48;5;4m ~/中文 \x1b[0m";
    let right = "時 14:21";
    // " ~/中文 " and "時 14:21" are 8 cells each.
    let line = |cols: usize| format!("{left}{}{right}", " ".repeat(cols - 16));
    let mut t = term(60, 8);
    feed(&mut t, &format!("{ZSH_MARKS}{}\r\n❯ ls\r\n\x1b]133;C\x07out\r\n", line(60)));
    feed(&mut t, &format!("{ZSH_MARKS}{}\r\n❯ ", line(60)));
    let before = grid_snapshot(&t);
    t.resize(30, 8);
    feed(&mut t, &format!("\r\r\x1b[A\x1b[0m\x1b[J{}\r\n❯ ", line(30)));
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), format!(" ~/中文 {}時 14:21", " ".repeat(14)));
    assert!(t.row(0).unwrap().cells()[22].flags.contains(Flags::WIDE));
    // Too narrow: one blank, then "時" goes to the next row whole.
    t.resize(10, 8);
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), " ~/中文");
    assert_eq!(text(&t, 1), "時 14:21");
    t.resize(9, 8);
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), " ~/中文");
    assert_eq!(text(&t, 1), "時 14:21");
    t.resize(60, 8);
    feed(&mut t, &format!("\r\r\x1b[A\x1b[0m\x1b[J{}\r\n❯ ", line(60)));
    assert_eq!(grid_snapshot(&t), before);
}
