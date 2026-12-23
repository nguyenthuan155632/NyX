//! Whether a text of a page shows something that was typed, though it may be
//! cut, masked, in other letters or with other spaces. A flow is kept as a file
//! and nothing typed may be in it, so what cannot be told counts as shown.
//!
//! Only letters and digits are compared, without case and accents.

use std::collections::HashSet;

use crate::find::push_norm;

/// A text shorter than this says nothing.
pub const TELLING: usize = 3;
/// Fewer letters than this are no piece of a text.
const PIECE: usize = 4;
/// A text of the page this long that is all in what was typed comes from there.
const SENTENCE: usize = 12;
/// A number has to be longer than a date for its last digits to stand for it.
const NUMBER: usize = 9;

/// Something that was typed into the page.
#[derive(Clone, PartialEq)]
pub struct Typed {
    pub value: String,
    pub secret: bool,
    /// How many of the steps that are recorded were done before it; `None` when
    /// it came before all of them.
    pub at: Option<usize>,
}

/// The letters and digits of a text, in words.
#[derive(Default)]
struct Bare {
    chars: Vec<char>,
    /// Where each word begins and ends in `chars`.
    words: Vec<(usize, usize)>,
}

impl Bare {
    fn of(text: &str) -> Bare {
        let mut bare = Bare::default();
        let (mut some, mut within) = (Vec::new(), false);
        for c in text.chars() {
            push_norm(c, &mut some);
            for c in some.drain(..) {
                if c.is_alphanumeric() {
                    if !within {
                        bare.words.push((bare.chars.len(), 0));
                    }
                    bare.chars.push(c);
                    within = true;
                } else if crate::find::combining_class(c) == 0 {
                    within = false;
                }
                if let Some(word) = bare.words.last_mut() {
                    word.1 = bare.chars.len();
                }
            }
        }
        bare
    }

    fn word(&self, (from, to): (usize, usize)) -> &[char] {
        &self.chars[from..to]
    }

    fn begins(&self, at: usize) -> bool {
        self.words.binary_search_by_key(&at, |w| w.0).is_ok()
    }

    fn ends(&self, at: usize) -> bool {
        self.words.binary_search_by_key(&at, |w| w.1).is_ok()
    }

    /// `part` is in it; `whole`: from the start of a word to the end of one.
    fn has(&self, part: &[char], whole: bool) -> bool {
        !part.is_empty() && self.chars.windows(part.len()).enumerate().any(|(at, w)| w == part && (!whole || (self.begins(at) && self.ends(at + part.len()))))
    }

    /// Without the words of `own`.
    fn beside(&self, own: &HashSet<Vec<char>>) -> Bare {
        let mut bare = Bare::default();
        for &word in &self.words {
            let word = self.word(word);
            if !own.contains(word) {
                bare.words.push((bare.chars.len(), bare.chars.len() + word.len()));
                bare.chars.extend(word);
            }
        }
        bare
    }
}

/// The words of `texts`, which the page had before something was typed.
pub fn words<'a>(texts: impl IntoIterator<Item = &'a str>) -> HashSet<Vec<char>> {
    let of = |text: &str| {
        let bare = Bare::of(text);
        bare.words.iter().map(|&w| bare.word(w).to_vec()).collect::<Vec<_>>()
    };
    texts.into_iter().flat_map(of).collect()
}

/// Texts of the page that stand together, made ready to be looked through.
pub struct Texts<'a> {
    raw: Vec<&'a str>,
    each: Vec<Bare>,
    all: Bare,
}

impl<'a> Texts<'a> {
    pub fn of(raw: Vec<&'a str>) -> Texts<'a> {
        Texts { each: raw.iter().map(|t| Bare::of(t)).collect(), all: Bare::of(&raw.join(" ")), raw }
    }
}

/// One thing to look for: all that was typed, a line of it, or the name an
/// address of post begins with.
struct Want {
    bare: Bare,
    secret: bool,
}

/// What was typed, made ready to be looked for in many texts.
pub struct Looked {
    wants: Vec<Want>,
    /// For what has too few letters: its characters without spaces.
    signs: Option<String>,
}

fn unspaced(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

impl Looked {
    pub fn new(value: &str, secret: bool) -> Looked {
        let want = |text: &str| Some(Want { bare: Bare::of(text), secret }).filter(|w| w.bare.chars.len() >= TELLING);
        let mut wants: Vec<Want> = want(value).into_iter().collect();
        let signs = unspaced(value);
        let signs = Some(signs).filter(|s| wants.is_empty() && s.chars().count() >= TELLING);
        if value.trim().contains('\n') {
            wants.extend(value.lines().filter_map(want));
        }
        if let Some((name, host)) = value.trim().split_once('@')
            && !secret
            && !name.contains(char::is_whitespace)
            && host.contains('.')
        {
            wants.extend(want(name));
        }
        Looked { wants, signs }
    }

    /// One of `texts` shows it, or all of them together do. `own`: the words
    /// the page had before.
    pub fn is_in(&self, texts: &Texts, own: &HashSet<Vec<char>>) -> bool {
        if let Some(signs) = &self.signs {
            return unspaced(&texts.raw.concat()).contains(signs.as_str());
        }
        let rest = texts.all.beside(own);
        self.wants.iter().any(|want| {
            // A password in the page is one, whatever was there before; but a
            // field may be called what somebody took for theirs.
            let word = want.bare.words.len() == 1 && want.bare.chars.iter().all(|c| c.is_alphabetic());
            let there = if want.secret && !word { &texts.all } else { &rest };
            there.has(&want.bare.chars, !want.secret)
                || want.split(&rest)
                || texts.each.iter().any(|text| want.pieces(&text.beside(own)))
                || texts.raw.iter().any(|text| want.cut(text) || want.masked(text))
        })
    }

    /// All of it is in `text`, in whatever letters and with whatever spaces:
    /// for an address.
    pub fn is_whole_in(&self, text: &str, own: &HashSet<Vec<char>>) -> bool {
        let bare = Bare::of(text).beside(own);
        self.wants.iter().any(|want| bare.has(&want.bare.chars, true))
    }
}

impl Want {
    /// Every word of it is in `text`, in whatever order.
    fn split(&self, text: &Bare) -> bool {
        let there: HashSet<&[char]> = text.words.iter().map(|&w| text.word(w)).collect();
        self.bare.words.len() > 1 && self.bare.words.iter().all(|&w| there.contains(self.bare.word(w)))
    }

    /// `text` has a piece of it that is more than chance.
    fn pieces(&self, text: &Bare) -> bool {
        let (want, long) = (&self.bare.chars, self.bare.chars.len());
        // Half of a password, or two thirds of another text in whole words.
        let least = if self.secret { long.div_ceil(2) } else { (2 * long).div_ceil(3) }.max(PIECE);
        if least <= text.chars.len() && least <= long {
            let runs: HashSet<&[char]> = want.windows(least).collect();
            let found = |at: usize| runs.contains(&text.chars[at..at + least]);
            let whole = |at: usize| {
                // Of a piece that begins with a word: to the end of one.
                self.bare.words.iter().any(|w| {
                    let same = text.chars[at..].iter().zip(&want[w.0..]).take_while(|(a, b)| a == b).count();
                    (least..=same).any(|n| text.ends(at + n) && self.bare.ends(w.0 + n))
                })
            };
            if (0..=text.chars.len() - least).any(|at| found(at) && (self.secret || (text.begins(at) && whole(at)))) {
                return true;
            }
        }
        // The last digits of a card or a telephone, or its first ones.
        let number = long >= NUMBER && want.iter().all(char::is_ascii_digit);
        let ends = |word: &[char]| word.len() >= PIECE && (want.starts_with(word) || want.ends_with(word));
        if (number || self.secret && long >= NUMBER) && text.words.iter().any(|&w| ends(text.word(w))) {
            return true;
        }
        text.words.len() > 1 && text.chars.len() >= SENTENCE && self.bare.has(&text.chars, true)
    }

    /// `text` was cut where it goes on: `Please call me ba…`.
    fn cut(&self, text: &str) -> bool {
        let text = text.replace("...", "…");
        let want = &self.bare.chars;
        text.match_indices('…').any(|(at, sign)| {
            let (before, after) = (Bare::of(&text[..at]), Bare::of(&text[at + sign.len()..]));
            let begins = before.words.iter().any(|w| before.chars.len() - w.0 >= TELLING && want.starts_with(&before.chars[w.0..]));
            begins || after.words.iter().any(|w| w.1 >= TELLING && want.ends_with(&after.chars[..w.1]))
        })
    }

    /// `text` has it with some of it masked: `a***a@b.test`, `•••• 1234`.
    fn masked(&self, text: &str) -> bool {
        const MASKS: [char; 7] = ['*', '•', '●', '∙', '·', '⁎', '＊'];
        let mask = |c: char| MASKS.contains(&c);
        let chars: Vec<char> = text.chars().collect();
        let want = &self.bare.chars;
        let bare = |part: &[char]| Bare::of(&part.iter().collect::<String>()).chars;
        let mut at = 0;
        while at < chars.len() {
            let from = at;
            while at < chars.len() && mask(chars[at]) {
                at += 1;
            }
            if at - from < 2 {
                at = at.max(from + 1);
                continue;
            }
            let side = |c: &char| !mask(*c) && !c.is_whitespace();
            let left = chars[..from].iter().rev().take_while(|c| side(c)).count();
            let gap = chars[at..].iter().take_while(|c| c.is_whitespace() || **c == '-').count();
            let right = chars[at + gap..].iter().take_while(|c| side(c)).count();
            let (before, after) = (bare(&chars[from - left..from]), bare(&chars[at + gap..at + gap + right]));
            // Between two masks it can stand anywhere.
            let inner = |end: Option<&char>, part: &[char]| end.is_some_and(|c| mask(*c)) && want.windows(part.len()).any(|w| w == part);
            let first = want.starts_with(&before) || inner((from - left).checked_sub(1).and_then(|i| chars.get(i)), &before);
            let last = want.ends_with(&after) || inner(chars.get(at + gap + right), &after);
            if first && last && before.len() + after.len() >= 2 {
                return true;
            }
        }
        false
    }
}
