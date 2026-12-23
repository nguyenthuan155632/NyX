//! Whether a text of a page shows something that was typed, though it may be
//! cut, masked, in other letters or with other spaces. A flow is kept as a file
//! and nothing typed may be in it, so what cannot be told counts as shown.
//!
//! Only letters and digits are compared, without case and accents.

use std::collections::{HashMap, HashSet};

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

type Start = [char; TELLING];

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
        if part.is_empty() || part.len() > self.chars.len() {
            return false;
        }
        if whole {
            return self.words.iter().any(|w| self.chars[w.0..].starts_with(part) && self.ends(w.0 + part.len()));
        }
        self.chars.windows(part.len()).any(|w| w == part)
    }

    /// What it begins with at each of its words, a word that short with what
    /// follows it.
    fn starts(&self) -> impl Iterator<Item = Start> {
        self.words.iter().filter_map(|w| self.chars.get(w.0..w.0 + TELLING)?.try_into().ok())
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

/// The words of `texts`, which the page had before something was typed. What has
/// signs is there as a whole besides, for `Looked::signs`.
pub fn words<'a>(texts: impl IntoIterator<Item = &'a str>) -> HashSet<Vec<char>> {
    let of = |text: &str| {
        let bare = Bare::of(text);
        let signs = Some(unspaced(text)).filter(|text| text.contains(|c: char| !c.is_alphanumeric())).map(|text| text.chars().collect());
        bare.words.iter().map(|&w| bare.word(w).to_vec()).chain(signs).collect::<Vec<_>>()
    };
    texts.into_iter().flat_map(of).collect()
}

/// Texts of the page that stand together, made ready to be looked through.
pub struct Texts<'a> {
    raw: Vec<&'a str>,
    each: Vec<Bare>,
    all: Bare,
    cuts: Vec<Cut>,
    masks: Vec<Mask>,
}

/// Those texts without the words that were there before.
struct Rest {
    each: Vec<Bare>,
    all: Bare,
    starts: HashSet<Start>,
    words: HashSet<Vec<char>>,
}

impl<'a> Texts<'a> {
    pub fn of(raw: Vec<&'a str>) -> Texts<'a> {
        let cuts = raw.iter().flat_map(|text| Cut::all(text)).collect();
        let masks = raw.iter().flat_map(|text| Mask::all(text)).collect();
        Texts { each: raw.iter().map(|t| Bare::of(t)).collect(), all: Bare::of(&raw.join(" ")), raw, cuts, masks }
    }

    fn beside(&self, own: &HashSet<Vec<char>>) -> Rest {
        let all = self.all.beside(own);
        let words = all.words.iter().map(|&w| all.word(w).to_vec()).collect();
        Rest { each: self.each.iter().map(|text| text.beside(own)).collect(), starts: all.starts().collect(), words, all }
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
    /// Which of them have a word that begins so, and which begin with such a
    /// word that is shorter: a text of thousands of lines is not asked for each.
    starts: HashMap<Start, Vec<usize>>,
    short: HashMap<Vec<char>, Vec<usize>>,
    /// Which can be told from some digits.
    numbers: Vec<usize>,
    /// For what has too few letters: its characters without spaces.
    signs: Option<String>,
    secret: bool,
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
            // A long text has many that are the same.
            let mut known = HashSet::new();
            wants.extend(value.lines().filter(|line| known.insert(line.trim())).filter_map(want));
        }
        if let Some((name, host)) = value.trim().split_once('@')
            && !secret
            && !name.contains(char::is_whitespace)
            && host.contains('.')
        {
            wants.extend(want(name));
        }
        let mut looked = Looked { wants, signs, secret, starts: HashMap::new(), short: HashMap::new(), numbers: Vec::new() };
        for (n, want) in looked.wants.iter().enumerate() {
            for start in want.bare.starts() {
                let all = looked.starts.entry(start).or_default();
                if all.last() != Some(&n) {
                    all.push(n);
                }
            }
            if let Some(&first) = want.bare.words.first().filter(|w| w.1 - w.0 < TELLING) {
                looked.short.entry(want.bare.word(first).to_vec()).or_default().push(n);
            }
            if want.bare.chars.len() >= NUMBER && (secret || want.bare.chars.iter().all(char::is_ascii_digit)) {
                looked.numbers.push(n);
            }
        }
        looked
    }

    /// One of `texts` shows it, or all of them together do. `own`: the words
    /// the page had before.
    pub fn is_in(&self, texts: &Texts, own: &HashSet<Vec<char>>) -> bool {
        if let Some(signs) = &self.signs {
            let was_there = !self.secret && own.iter().any(|text| text.iter().collect::<String>().contains(signs.as_str()));
            return !was_there && unspaced(&texts.raw.concat()).contains(signs.as_str());
        }
        let rest = texts.beside(own);
        let cut = |want: &Want| texts.cuts.iter().any(|cut| want.cut(cut)) || texts.masks.iter().any(|mask| want.masked(mask));
        if self.numbers.iter().any(|&n| self.wants[n].numbers(&rest)) || (texts.cuts.len() + texts.masks.len() > 0 && self.wants.iter().any(cut)) {
            return true;
        }
        self.near(&rest).into_iter().any(|n| {
            let want = &self.wants[n];
            // A password in the page is one, whatever was there before; but a
            // field may be called what somebody took for theirs.
            let word = want.bare.words.len() == 1 && want.bare.chars.iter().all(|c| c.is_alphabetic());
            let there = if want.secret && !word { &texts.all } else { &rest.all };
            there.has(&want.bare.chars, !want.secret) || want.split(&rest) || rest.each.iter().any(|text| want.pieces(text))
        })
    }

    /// Which are worth a closer look. What is no secret is found from the start
    /// of a word on, or in words of its own.
    fn near(&self, rest: &Rest) -> Vec<usize> {
        if self.wants.first().is_some_and(|want| want.secret) {
            return (0..self.wants.len()).collect();
        }
        let long = rest.starts.iter().filter_map(|start| self.starts.get(start));
        let short = rest.words.iter().filter_map(|word| self.short.get(word));
        let mut near: Vec<usize> = long.chain(short).flatten().copied().collect();
        near.sort_unstable();
        near.dedup();
        near
    }

    /// All of it is in `text`, in whatever letters and with whatever spaces:
    /// for an address.
    pub fn is_whole_in(&self, text: &str, own: &HashSet<Vec<char>>) -> bool {
        let bare = Bare::of(text).beside(own);
        self.wants.iter().any(|want| bare.has(&want.bare.chars, true))
    }
}

impl Want {
    /// Every word of it is there, in whatever order.
    fn split(&self, rest: &Rest) -> bool {
        self.bare.words.len() > 1 && self.bare.words.iter().all(|&w| rest.words.contains(self.bare.word(w)))
    }

    /// The last digits of a card or a telephone are there, or its first ones.
    fn numbers(&self, rest: &Rest) -> bool {
        let want = &self.bare.chars;
        rest.words.iter().any(|word| word.len() >= PIECE && (want.starts_with(word) || want.ends_with(word)))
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
        text.words.len() > 1 && text.chars.len() >= SENTENCE && self.bare.has(&text.chars, true)
    }

    /// See `Cut`.
    fn cut(&self, cut: &Cut) -> bool {
        let want = &self.bare.chars;
        cut.before.iter().any(|part| want.starts_with(part)) || cut.after.iter().any(|part| want.ends_with(part))
    }

    /// See `Mask`.
    fn masked(&self, mask: &Mask) -> bool {
        let want = &self.bare.chars;
        // Between two masks it can stand anywhere.
        let inner = |between: bool, part: &[char]| between && want.windows(part.len().max(1)).any(|w| w == part);
        (want.starts_with(&mask.before) || inner(mask.opens, &mask.before)) && (want.ends_with(&mask.after) || inner(mask.goes_on, &mask.after))
    }
}

/// A place where a text was cut where it goes on: `Please call me ba…`.
struct Cut {
    /// What may be the start of the whole: from each word on up to there.
    before: Vec<Vec<char>>,
    /// And the end of it.
    after: Vec<Vec<char>>,
}

impl Cut {
    fn all(text: &str) -> Vec<Cut> {
        let text = text.replace("...", "…");
        let one = |(at, sign): (usize, &str)| {
            let (before, after) = (Bare::of(&text[..at]), Bare::of(&text[at + sign.len()..]));
            let long = |part: &Vec<char>| part.len() >= TELLING;
            Cut {
                before: before.words.iter().map(|w| before.chars[w.0..].to_vec()).filter(long).collect(),
                after: after.words.iter().map(|w| after.chars[..w.1].to_vec()).filter(long).collect(),
            }
        };
        text.match_indices('…').map(one).collect()
    }
}

/// Some of a text is masked: `a***a@b.test`, `•••• 1234`.
struct Mask {
    before: Vec<char>,
    after: Vec<char>,
    /// Another mask stands before `before`, and after `after`.
    opens: bool,
    goes_on: bool,
}

impl Mask {
    fn all(text: &str) -> Vec<Mask> {
        const MASKS: [char; 7] = ['*', '•', '●', '∙', '·', '⁎', '＊'];
        let mask = |c: char| MASKS.contains(&c);
        let chars: Vec<char> = text.chars().collect();
        let bare = |part: &[char]| Bare::of(&part.iter().collect::<String>()).chars;
        let mut all = Vec::new();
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
            if before.len() + after.len() >= 2 {
                let is = |c: Option<&char>| c.is_some_and(|c| mask(*c));
                all.push(Mask { before, after, opens: is((from - left).checked_sub(1).and_then(|i| chars.get(i))), goes_on: is(chars.get(at + gap + right)) });
            }
        }
        all
    }
}
