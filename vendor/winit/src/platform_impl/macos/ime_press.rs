//! What one key press delivers to the app while an input method may be
//! composing, worked out from the `NSTextInputClient` calls AppKit makes
//! during `interpretKeyEvents:`.
//!
//! Upstream winit turns `insertText:` into `Ime::Commit` only while there is
//! marked text, and then hides the key press. An input method that ends a word
//! by clearing the marked text and inserting the word and the ending key's own
//! text (Vietnamese Telex and VNI with space, `[` for ư, ...) lost that text,
//! and a `doCommandBySelector:` after a commit (Enter, Tab, arrows, Ctrl+C, Cmd
//! shortcuts) was dropped. Here every inserted string is kept, in order, and
//! delivered either as commits or, for plain typing, as the key press itself.
//!
//! This file depends on nothing from AppKit or the rest of winit so it can be
//! tested on its own.

#[derive(Debug, Eq, PartialEq, Clone, Copy, Default)]
pub(crate) enum ImeState {
    #[default]
    /// The IME events are disabled, so only `ReceivedCharacter` is being sent to the user.
    Disabled,

    /// The ground state of enabled IME input. It means that both Preedit and regular keyboard
    /// input could be start from it.
    Ground,

    /// The IME is in preedit.
    Preedit,

    /// The text was just committed, so the next input from the keyboard must be ignored.
    Committed,
}

/// The `NSTextInputClient` calls made for one `keyDown:`.
#[derive(Debug, Default)]
pub(crate) struct KeyPress {
    old_state: ImeState,
    /// Every string inserted, in order, and whether upstream winit would have
    /// committed it (inserted over marked text with the IME enabled).
    inserts: Vec<(String, bool)>,
    /// `doCommandBySelector:` ran after a commit in this press.
    command_after_commit: bool,
    /// `doCommandBySelector:` ran outside a commit: the press is a command.
    forward: bool,
}

/// What a key press sends to the app: commits first, then the key press.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub commits: Vec<String>,
    pub key: bool,
}

impl KeyPress {
    pub fn new(state: ImeState) -> Self {
        Self { old_state: state, ..Self::default() }
    }

    /// `insertText:replacementRange:`.
    pub fn insert(&mut self, state: &mut ImeState, text: String, has_marked_text: bool) {
        // Control characters come from the key itself, which is delivered.
        if text.is_empty() || text.chars().next().is_some_and(char::is_control) {
            return;
        }
        let commit = has_marked_text && *state != ImeState::Disabled;
        if commit {
            *state = ImeState::Committed;
        }
        self.inserts.push((text, commit));
    }

    /// `doCommandBySelector:`.
    pub fn command(&mut self, state: &mut ImeState, has_marked_text: bool) {
        // The key confirmed a composition. Upstream drops it here; whether it
        // still reaches the app is decided in `finish`.
        if *state == ImeState::Committed {
            self.command_after_commit = true;
            return;
        }
        self.forward = true;
        if has_marked_text && *state == ImeState::Preedit {
            // Leave preedit so that we also report the key-up for this key.
            *state = ImeState::Ground;
        }
    }

    /// After `interpretKeyEvents:`, for a key whose event has these
    /// `characters` and Ctrl or Cmd held.
    pub fn finish(self, state: &mut ImeState, characters: &str, ctrl: bool, cmd: bool) -> Delivery {
        let had_ime_input = match *state {
            ImeState::Committed => {
                // Allow normal input after the commit.
                *state = ImeState::Ground;
                true
            },
            ImeState::Preedit => true,
            // `key_down` could result in preedit clear, so compare old and current state.
            current => self.old_state != current,
        };
        // Text inserted outside a composition is normally the key's own text.
        // When it is not, the input method typed it.
        let typed: String = self
            .inserts
            .iter()
            .filter(|(_, commit)| !commit)
            .map(|(text, _)| text.as_str())
            .collect();
        let replaced = !typed.is_empty() && typed != characters;
        // A command after a commit (Enter, Tab, arrows, Backspace, Escape,
        // Ctrl or Cmd combinations) was passed on by the input method: the app
        // gets the key. A text key there is the input method's business, and
        // its text, if any, came through `insertText:`.
        // A Cmd press is a shortcut, never text: it always reaches the app,
        // even if the input method kept it to itself.
        let key = !(had_ime_input || replaced)
            || self.forward
            || cmd
            || (self.command_after_commit && !types_text(characters, ctrl, cmd));
        // The key's own text travels with the key; everything else is a commit.
        let own_text = key && !replaced;
        let commits = self
            .inserts
            .into_iter()
            .filter(|(_, commit)| *commit || !own_text)
            .map(|(text, _)| text)
            .collect();
        Delivery { commits, key }
    }
}

/// Whether a key with these `characters` and modifiers types text: not with
/// Ctrl or Cmd held, nor for keys whose characters are control characters or
/// AppKit function keys (U+F700..U+F8FF: arrows, Home, F1, ...).
pub(crate) fn types_text(characters: &str, ctrl: bool, cmd: bool) -> bool {
    !ctrl
        && !cmd
        && characters.chars().any(|c| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c))
}

#[cfg(test)]
mod tests {
    //! Key presses replayed as the `NSTextInputClient` calls AppKit makes for
    //! them. The calls for a given input method are recorded from how it is
    //! known to behave, not from AppKit itself.

    use super::*;

    #[derive(Clone, Copy)]
    enum Call<'a> {
        /// `setMarkedText:selectedRange:replacementRange:`.
        Mark(&'a str),
        /// `unmarkText`.
        Unmark,
        /// `insertText:replacementRange:`.
        Insert(&'a str),
        /// `doCommandBySelector:`.
        Command,
    }
    use Call::*;

    /// The parts of the view's state the logic depends on.
    #[derive(Default)]
    struct View {
        state: ImeState,
        marked: bool,
    }

    impl View {
        fn enabled() -> Self {
            Self { state: ImeState::Ground, marked: false }
        }

        /// `keyDown:` for a key with these characters, without Ctrl or Cmd.
        fn key(&mut self, characters: &str, calls: &[Call]) -> Delivery {
            self.key_with(characters, false, false, calls)
        }

        fn key_with(
            &mut self,
            characters: &str,
            ctrl: bool,
            cmd: bool,
            calls: &[Call],
        ) -> Delivery {
            let mut press = KeyPress::new(self.state);
            for call in calls {
                match *call {
                    Mark(text) => {
                        self.marked = !text.is_empty();
                        self.state = if self.marked { ImeState::Preedit } else { ImeState::Ground };
                    },
                    Unmark => {
                        self.marked = false;
                        if self.state != ImeState::Disabled {
                            self.state = ImeState::Ground;
                        }
                    },
                    Insert(text) => press.insert(&mut self.state, text.to_owned(), self.marked),
                    Command => press.command(&mut self.state, self.marked),
                }
            }
            if self.state == ImeState::Committed {
                self.marked = false;
            }
            press.finish(&mut self.state, characters, ctrl, cmd)
        }
    }

    fn commits(texts: &[&str]) -> Delivery {
        Delivery { commits: texts.iter().map(|t| t.to_string()).collect(), key: false }
    }

    fn key_only() -> Delivery {
        Delivery { commits: Vec::new(), key: true }
    }

    fn commits_then_key(texts: &[&str]) -> Delivery {
        Delivery { key: true, ..commits(texts) }
    }

    /// Composing keys only update the marked text.
    fn compose(view: &mut View, keys: &[(&str, &str)]) {
        for (key, marked) in keys {
            assert_eq!(view.key(key, &[Mark(marked)]), commits(&[]), "{key}");
        }
    }

    #[test]
    fn plain_typing_is_the_key_itself() {
        for mut view in [View::default(), View::enabled()] {
            assert_eq!(view.key("a", &[Insert("a")]), key_only());
            assert_eq!(view.key("A", &[Insert("A")]), key_only());
            assert_eq!(view.key(" ", &[Insert(" ")]), key_only());
            // Enter, Tab, arrows and Ctrl+C become commands.
            assert_eq!(view.key("\r", &[Command]), key_only());
            assert_eq!(view.key("\u{f700}", &[Command]), key_only());
            assert_eq!(view.key_with("\u{3}", true, false, &[Command]), key_only());
            // Key repeat is the same press again.
            assert_eq!(view.key("a", &[Insert("a")]), key_only());
        }
    }

    #[test]
    fn telex_word_ended_by_space() {
        // "vieetj" composes "việt"; space commits it and types the space.
        // Input methods do this in more than one way: all give the same text.
        let endings: [&[Call]; 4] = [
            &[Insert("việt"), Mark(""), Insert(" ")],
            &[Insert("việt"), Insert(" ")],
            &[Mark(""), Insert("việt"), Insert(" ")],
            &[Unmark, Insert("việt ")],
        ];
        for ending in endings {
            let mut view = View::enabled();
            compose(
                &mut view,
                &[
                    ("v", "v"),
                    ("i", "vi"),
                    ("e", "vie"),
                    ("e", "viê"),
                    ("t", "viêt"),
                    ("j", "việt"),
                ],
            );
            let got = view.key(" ", ending);
            assert!(!got.key, "the space is not sent twice");
            assert_eq!(got.commits.concat(), "việt ");
            // The next word starts cleanly.
            assert_eq!(view.key("N", &[Mark("N")]), commits(&[]));
        }
    }

    #[test]
    fn vni_tone_digit_then_space() {
        let mut view = View::enabled();
        compose(
            &mut view,
            &[("v", "v"), ("i", "vi"), ("e", "vie"), ("t", "viet"), ("6", "viêt"), ("5", "việt")],
        );
        assert_eq!(
            view.key(" ", &[Insert("việt"), Mark(""), Insert(" ")]),
            commits(&["việt", " "])
        );
    }

    #[test]
    fn telex_brackets_type_horn_letters() {
        let mut view = View::enabled();
        compose(&mut view, &[("t", "t"), ("[", "tư")]);
        assert_eq!(view.key(" ", &[Insert("tư"), Mark(""), Insert(" ")]), commits(&["tư", " "]));
        // `[` typed as ư without marking it first.
        assert_eq!(view.key("[", &[Insert("ư")]), commits(&["ư"]));
        assert_eq!(view.key("]", &[Insert("ơ")]), commits(&["ơ"]));
    }

    #[test]
    fn word_followed_by_shift_letter() {
        // "Việt" then Shift+N without a space: the word is committed and "N"
        // starts the next one.
        let mut view = View::enabled();
        compose(
            &mut view,
            &[("V", "V"), ("i", "Vi"), ("e", "Vie"), ("e", "Viê"), ("t", "Viêt"), ("j", "Việt")],
        );
        assert_eq!(view.key("N", &[Insert("Việt"), Mark("N")]), commits(&["Việt"]));
        assert_eq!(view.state, ImeState::Preedit);
    }

    #[test]
    fn enter_and_tab_while_composing() {
        // The input method commits the word and passes the key on.
        for key in ["\r", "\t", "\u{7f}", "\u{1b}", "\u{f702}"] {
            let mut view = View::enabled();
            compose(&mut view, &[("a", "a"), ("s", "á")]);
            assert_eq!(view.key(key, &[Insert("á"), Command]), commits_then_key(&["á"]), "{key:?}");
            assert_eq!(view.key("b", &[Mark("b")]), commits(&[]));
        }
        // Or clears the marked text, types the word and passes the key on.
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a"), ("s", "á")]);
        assert_eq!(view.key("\r", &[Mark(""), Insert("á"), Command]), commits_then_key(&["á"]));
        // Or passes the key on and keeps composing.
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a")]);
        assert_eq!(view.key("\r", &[Command]), key_only());
    }

    #[test]
    fn ctrl_and_cmd_while_composing() {
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a"), ("s", "á")]);
        assert_eq!(
            view.key_with("\u{3}", true, false, &[Insert("á"), Command]),
            commits_then_key(&["á"])
        );
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a"), ("s", "á")]);
        assert_eq!(
            view.key_with("t", false, true, &[Insert("á"), Command]),
            commits_then_key(&["á"])
        );
    }

    #[test]
    fn cmd_presses_always_reach_the_app() {
        // Even when the input method keeps composing and asks for nothing.
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a")]);
        assert_eq!(view.key_with("q", false, true, &[Mark("a")]), key_only());
        // Or commits and asks for nothing.
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a")]);
        assert_eq!(view.key_with("q", false, true, &[Insert("a")]), commits_then_key(&["a"]));
    }

    #[test]
    fn a_text_key_after_a_commit_is_not_sent_twice() {
        // An input method that commits and then asks for a command on a
        // printable key: its text, if any, comes through `insertText:`.
        let mut view = View::enabled();
        compose(&mut view, &[("h", "ㅎ")]);
        assert_eq!(view.key(" ", &[Insert("ㅎ"), Command]), commits(&["ㅎ"]));
    }

    #[test]
    fn dead_key_then_space() {
        // US International: `^` is marked, space commits it alone.
        let mut view = View::enabled();
        assert_eq!(view.key("", &[Mark("^")]), commits(&[]));
        assert_eq!(view.key(" ", &[Insert("^")]), commits(&["^"]));
        // Dead key then a letter that combines.
        assert_eq!(view.key("", &[Mark("^")]), commits(&[]));
        assert_eq!(view.key("e", &[Insert("ê")]), commits(&["ê"]));
        // The first dead key ever, from the disabled state.
        let mut view = View::default();
        assert_eq!(view.key("", &[Mark("´")]), commits(&[]));
        assert_eq!(view.key("e", &[Insert("é")]), commits(&["é"]));
    }

    #[test]
    fn pinyin_candidates() {
        let mut view = View::enabled();
        compose(
            &mut view,
            &[("n", "n"), ("i", "ni"), ("h", "ni h"), ("a", "ni ha"), ("o", "ni hao")],
        );
        // Space picks the first candidate and types nothing else.
        assert_eq!(view.key(" ", &[Insert("你好")]), commits(&["你好"]));
        compose(&mut view, &[("n", "n"), ("i", "ni")]);
        // A digit picks that candidate.
        assert_eq!(view.key("2", &[Insert("你")]), commits(&["你"]));
        // Plain typing goes on afterwards.
        assert_eq!(view.key_with("\u{3}", true, false, &[Command]), key_only());
    }

    #[test]
    fn keys_after_a_commit_are_delivered() {
        let mut view = View::enabled();
        compose(&mut view, &[("a", "a")]);
        assert_eq!(view.key(" ", &[Insert("a"), Mark(""), Insert(" ")]), commits(&["a", " "]));
        assert_eq!(view.key("\r", &[Command]), key_only());
        assert_eq!(view.key("1", &[Insert("1")]), key_only());
    }

    #[test]
    fn text_keys() {
        assert!(types_text("a", false, false));
        assert!(types_text(" ", false, false));
        assert!(types_text("ư", false, false));
        assert!(!types_text("a", true, false));
        assert!(!types_text("a", false, true));
        for key in ["", "\r", "\t", "\u{7f}", "\u{1b}", "\u{f700}", "\u{f704}"] {
            assert!(!types_text(key, false, false), "{key:?}");
        }
    }
}
