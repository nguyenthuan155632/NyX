//! How an element of a page is told again without its number: what is kept of
//! it (`Element`), and which of the elements that are there now is meant
//! (`choose`). Nothing is weighed: what has to be the same and in which order
//! the rest decides is written down in `choose`, and when that leaves none, or
//! more than one, there is no answer.

use serde::{Deserialize, Serialize};

use crate::pagescript::ElementKind;

/// What the page's script says of an element that is there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Traits {
    /// Its number, where it was looked for.
    #[serde(default, rename = "ref")]
    pub number: Option<u32>,
    pub kind: ElementKind,
    pub name: String,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub file: bool,
    #[serde(default)]
    pub near: Option<String>,
    /// The other texts of the row or the card it is in, in their order.
    #[serde(default)]
    pub rows: Vec<RowText>,
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub form: Option<String>,
    #[serde(default)]
    pub landmark: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub sends: Option<Sends>,
    #[serde(default)]
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RowText {
    pub text: String,
    /// What stands above its column.
    #[serde(default)]
    pub column: Option<String>,
    /// It comes before the element.
    #[serde(default)]
    pub before: bool,
}

/// An element that is acted on, with those that are of its kind and have its
/// name.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Seen {
    #[serde(flatten)]
    pub it: Traits,
    #[serde(default)]
    pub others: Vec<Traits>,
    /// Which of them it is, from 1 on, and how many there are.
    pub place: (u32, u32),
}

/// What was found for an element that is looked for.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Sought {
    /// Those of its kind with its name, and its row if it has one.
    pub found: Vec<Traits>,
    /// There are more of them.
    #[serde(default)]
    pub over: bool,
    /// Others that have something of it.
    #[serde(default)]
    pub near: Vec<Traits>,
}

/// Where the form of an element goes: the site as an origin, empty for what is
/// none of the web.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sends {
    pub to: String,
    pub method: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
}

/// What can tell one of several equal elements, in the order it is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Landmark,
    Form,
    Heading,
    Id,
    Field,
    Near,
}

const ORDER: [By; 6] = [By::Landmark, By::Form, By::Heading, By::Id, By::Field, By::Near];

fn no(value: &bool) -> bool {
    !value
}

/// What is kept of an element.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub kind: ElementKind,
    pub name: String,
    /// It is a password field.
    #[serde(default, skip_serializing_if = "no")]
    pub secret: bool,
    /// It takes files.
    #[serde(default, skip_serializing_if = "no")]
    pub file: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<Row>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landmark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends: Option<Sends>,
    /// The site a link leads to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Which of its equals it was, and how many there were: only told, never
    /// used to choose.
    pub place: (u32, u32),
    /// What told it from its equals, besides the row: that has to be so again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apart: Vec<By>,
}

/// Why no element is the one.
#[derive(Clone, Debug, PartialEq)]
pub enum Not {
    None,
    /// So many are.
    Several(usize),
    /// Nothing told it from its equals when it was kept.
    Alike(u32),
    /// It is there, but its form or its link leads elsewhere.
    Elsewhere { was: String, is: String },
}

impl Element {
    /// What is kept of `seen`; an error when nothing in it could tell it.
    pub fn of(seen: &Seen) -> Result<Element, String> {
        let it = &seen.it;
        let same = |a: &RowText, b: &RowText| a.text == b.text && a.column == b.column;
        let own = it.rows.iter().find(|text| !seen.others.iter().any(|o| o.rows.iter().any(|other| same(other, text))));
        // A link that begins its row is what the row is called.
        let begins = it.kind == ElementKind::Link && seen.place.1 < 2 && !it.rows.iter().any(|t| t.before);
        let row = own.filter(|_| !begins).map(|t| Row { text: t.text.clone(), column: t.column.clone() });
        let mut kept = Element {
            kind: it.kind,
            name: it.name.clone(),
            secret: it.secret,
            file: it.file,
            row,
            landmark: it.landmark.clone(),
            form: it.form.clone(),
            heading: it.heading.clone(),
            id: it.id.clone(),
            field: it.field.clone(),
            near: it.near.clone(),
            sends: it.sends.clone(),
            link: it.link.clone(),
            place: seen.place,
            apart: Vec::new(),
        };
        if kept.name.is_empty() && kept.mark().is_none() {
            return Err("it has no name, label or attribute to find it by".into());
        }
        if kept.row.is_none() && seen.place.1 > 1 {
            kept.apart = kept.tells(&seen.others);
        }
        Ok(kept)
    }

    /// What tells it from `others`: one thing if one does, else those that do
    /// together, else nothing.
    fn tells(&self, others: &[Traits]) -> Vec<By> {
        let has = |by: By| self.by(by).is_some();
        if let Some(one) = ORDER.into_iter().find(|&by| has(by) && !others.iter().any(|o| self.same(by, o))) {
            return vec![one];
        }
        let (mut left, mut all): (Vec<&Traits>, Vec<By>) = (others.iter().collect(), Vec::new());
        for by in ORDER.into_iter().filter(|&by| has(by)) {
            let before = left.len();
            left.retain(|o| self.same(by, o));
            if left.len() < before {
                all.push(by);
            }
        }
        if left.is_empty() { all } else { Vec::new() }
    }

    fn by(&self, by: By) -> Option<&String> {
        match by {
            By::Landmark => &self.landmark,
            By::Form => &self.form,
            By::Heading => &self.heading,
            By::Id => &self.id,
            By::Field => &self.field,
            By::Near => &self.near,
        }
        .as_ref()
    }

    fn same(&self, by: By, other: &Traits) -> bool {
        let theirs = match by {
            By::Landmark => &other.landmark,
            By::Form => &other.form,
            By::Heading => &other.heading,
            By::Id => &other.id,
            By::Field => &other.field,
            By::Near => &other.near,
        };
        self.by(by) == theirs.as_ref()
    }

    /// What stands for the name of an element that has none.
    fn mark(&self) -> Option<By> {
        [By::Id, By::Field, By::Near].into_iter().find(|&by| self.by(by).is_some())
    }

    /// Something kept of it that it can be told without: one that `shows` what
    /// may not be kept if any does, else what is asked last.
    pub fn spare(&mut self, shows: impl Fn(&str) -> bool) -> Option<&mut Option<String>> {
        let mark = self.mark().filter(|_| self.name.is_empty());
        let mut left = ORDER.into_iter().filter(|by| !self.apart.contains(by) && mark != Some(*by) && self.by(*by).is_some());
        let by = left.clone().find(|&by| self.by(by).is_some_and(|text| shows(text))).or_else(|| left.next_back())?;
        Some(match by {
            By::Landmark => &mut self.landmark,
            By::Form => &mut self.form,
            By::Heading => &mut self.heading,
            By::Id => &mut self.id,
            By::Field => &mut self.field,
            By::Near => &mut self.near,
        })
    }

    /// Its row, if it has one, is that of `other`.
    fn row_of(&self, other: &Traits) -> bool {
        self.row.as_ref().is_none_or(|row| other.rows.iter().any(|t| t.text == row.text && (row.column.is_none() || t.column == row.column)))
    }

    /// `other` has all that has to be the same.
    fn fits(&self, other: &Traits) -> bool {
        (self.kind, self.secret, self.file) == (other.kind, other.secret, other.file)
            && self.name == other.name
            && (!self.name.is_empty() || self.mark().is_some_and(|by| self.same(by, other)))
            && self.row_of(other)
            && self.apart.iter().all(|&by| self.same(by, other))
    }

    /// What is typed there is a text, and not `true` and the like.
    pub fn takes_words(&self) -> bool {
        !matches!(self.kind, ElementKind::Check | ElementKind::Radio)
    }

    /// Nothing told it from its equals.
    pub fn alike(&self) -> bool {
        self.place.1 > 1 && self.row.is_none() && self.apart.is_empty()
    }

    /// Its words for a person: `button “Pay”, row “8841”`.
    pub fn words(&self) -> String {
        let name = if self.name.is_empty() {
            self.mark().and_then(|by| self.by(by)).map(|mark| format!("without a name ({mark})")).unwrap_or_default()
        } else {
            format!("“{}”", self.name)
        };
        let row = self.row.as_ref().map(|row| match &row.column {
            Some(column) => format!(", row “{}” ({column})", row.text),
            None => format!(", row “{}”", row.text),
        });
        let apart: String = self.apart.iter().filter_map(|&by| Some(format!(", {} “{}”", word(by), self.by(by)?))).collect();
        format!("{} {name}{}{apart}", kind(self.kind), row.unwrap_or_default())
    }
}

fn kind(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Link => "link",
        ElementKind::Button => "button",
        ElementKind::Field => "field",
        ElementKind::Area => "text area",
        ElementKind::Select => "list",
        ElementKind::Check => "check box",
        ElementKind::Radio => "radio button",
        ElementKind::Other => "element",
    }
}

fn word(by: By) -> &'static str {
    match by {
        By::Landmark => "in",
        By::Form => "form",
        By::Heading => "under",
        By::Id => "id",
        By::Field => "name",
        By::Near => "next to",
    }
}

/// Which of `sought` is `want`: its place in `sought.found`.
///
/// 1. Has to be the same: the kind; whether it is a password field, and one for
///    files; the name, to the letter; the row, if it was in one; and what told
///    it from its equals when it was kept. Without a name the first there is of
///    id, `name` and the words next to it has to be the same.
/// 2. If several are left: those in the same landmark, then form, under the
///    same heading, with the same id, the same `name`, next to the same words.
///    Each only when it leaves any.
/// 3. Of the one that is left, the site its form or its link goes to.
///
/// Anything else may differ: where it stands, numbers, other attributes.
pub fn choose(want: &Element, sought: &Sought) -> Result<usize, Not> {
    if want.alike() {
        return Err(Not::Alike(want.place.1));
    }
    let mut left: Vec<usize> = (0..sought.found.len()).filter(|&i| want.fits(&sought.found[i])).collect();
    if sought.over {
        return Err(Not::Several(left.len()));
    }
    for by in ORDER {
        if left.len() > 1 && want.by(by).is_some() {
            let same: Vec<usize> = left.iter().copied().filter(|&i| want.same(by, &sought.found[i])).collect();
            if !same.is_empty() {
                left = same;
            }
        }
    }
    let [one] = left[..] else {
        return Err(if left.is_empty() { Not::None } else { Not::Several(left.len()) });
    };
    let it = &sought.found[one];
    if want.sends != it.sends {
        let says = |s: &Option<Sends>| match s {
            None => "no form".to_string(),
            Some(s) => format!("{} ({})", if s.to.is_empty() { "no site" } else { &s.to }, s.method),
        };
        return Err(Not::Elsewhere { was: says(&want.sends), is: says(&it.sends) });
    }
    if want.link != it.link {
        let says = |s: &Option<String>| s.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "no site".into());
        return Err(Not::Elsewhere { was: says(&want.link), is: says(&it.link) });
    }
    Ok(one)
}

/// The elements that come nearest to `want`, at most three. First what fits
/// when that is several; then by what they share with it, the first that
/// differs deciding: the name, the id, the `name`, the row, a word of the name.
pub fn nearest<'a>(want: &Element, sought: &'a Sought) -> Vec<&'a Traits> {
    let words = |name: &str| name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(String::from).collect::<Vec<_>>();
    let wanted = words(&want.name);
    let shares = |t: &Traits| {
        [
            want.fits(t),
            want.name == t.name && !t.name.is_empty(),
            want.id.is_some() && want.same(By::Id, t),
            want.field.is_some() && want.same(By::Field, t),
            want.row.is_some() && want.row_of(t),
            words(&t.name).iter().any(|w| wanted.contains(w)),
            want.kind == t.kind,
        ]
    };
    let mut all: Vec<(&Traits, [bool; 7])> = Vec::new();
    for t in sought.found.iter().chain(&sought.near) {
        let shared = shares(t);
        if shared[..6].contains(&true) && !all.iter().any(|(other, _)| other.number == t.number) {
            all.push((t, shared));
        }
    }
    all.sort_by_key(|(_, shared)| std::cmp::Reverse(*shared));
    all.into_iter().take(3).map(|(t, _)| t).collect()
}

/// `e14 button “Pay now”, row “8841”, under “Orders”`.
pub fn line(t: &Traits) -> String {
    let id = t.number.map(|n| format!("e{n} ")).unwrap_or_default();
    let row = t.rows.first().map(|r| format!(", row “{}”", r.text)).unwrap_or_default();
    let under = t.heading.as_ref().map(|h| format!(", under “{h}”")).unwrap_or_default();
    format!("{id}{} “{}”{row}{under}", kind(t.kind), t.name)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn button(name: &str) -> Traits {
        serde_json::from_value(serde_json::json!({ "kind": "button", "name": name })).unwrap()
    }

    fn row(mut t: Traits, texts: &[&str]) -> Traits {
        t.rows = texts.iter().map(|text| RowText { text: text.to_string(), column: None, before: true }).collect();
        t
    }

    fn kept(it: Traits, others: &[Traits]) -> Element {
        Element::of(&Seen { it, others: others.to_vec(), place: (1, 1 + others.len() as u32) }).unwrap()
    }

    fn found(all: &[Traits]) -> Sought {
        let number = |(n, t): (usize, &Traits)| Traits { number: Some(n as u32 + 1), ..t.clone() };
        Sought { found: all.iter().enumerate().map(number).collect(), ..Sought::default() }
    }

    #[test]
    fn one_with_the_same_name_is_it_whatever_else_changed() {
        let mut then = button("Pay");
        (then.id, then.heading, then.landmark) = (Some("pay".into()), Some("Order".into()), Some("main".into()));
        let want = kept(then, &[]);
        assert_eq!(choose(&want, &found(&[button("Cancel"), button("Pay")])), Ok(1));
        assert_eq!(choose(&want, &found(&[button("Pay now")])), Err(Not::None));
        assert_eq!(choose(&want, &found(&[Traits { kind: ElementKind::Link, ..button("Pay") }])), Err(Not::None));
        assert_eq!(choose(&want, &found(&[Traits { secret: true, ..button("Pay") }])), Err(Not::None));
    }

    #[test]
    fn equals_are_told_apart_by_their_row_or_not_at_all() {
        let (a, b) = (row(button("Pay"), &["1 May", "8841"]), row(button("Pay"), &["1 May", "8842"]));
        let want = kept(a.clone(), std::slice::from_ref(&b));
        assert_eq!(want.row.as_ref().unwrap().text, "8841", "the first that the others lack");
        assert_eq!(choose(&want, &found(&[b.clone(), a.clone()])), Ok(1));
        assert_eq!(choose(&want, &found(std::slice::from_ref(&b))), Err(Not::None), "alone, but in another row");
        assert_eq!(choose(&want, &found(&[a.clone(), a.clone()])), Err(Not::Several(2)));
        // One that was alone is held to its row as well.
        assert_eq!(choose(&kept(a, &[]), &found(&[row(button("Pay"), &["2 May", "8842"])])), Err(Not::None));
        let want = kept(button("Pay"), &[button("Pay")]);
        assert!(want.alike());
        assert_eq!(choose(&want, &found(&[button("Pay")])), Err(Not::Alike(2)), "which of the two is left is not known");
    }

    #[test]
    fn a_link_that_begins_its_row_needs_no_row() {
        let link = |before| Traits { kind: ElementKind::Link, rows: vec![RowText { text: "Draft".into(), column: None, before }], ..button("Invoice 12") };
        assert_eq!(kept(link(false), &[]).row, None);
        assert!(kept(link(true), &[]).row.is_some());
    }

    #[test]
    fn what_told_it_from_its_equals_has_to_be_so_again() {
        let under = |heading: &str, id: &str| Traits { heading: Some(heading.into()), id: Some(id.into()), ..button("Save") };
        let want = kept(under("Billing", "a"), &[under("Shipping", "b")]);
        assert_eq!(want.apart, [By::Heading]);
        assert_eq!(choose(&want, &found(&[under("Shipping", "a")])), Err(Not::None));
        assert_eq!(choose(&want, &found(&[under("Shipping", "a"), under("Billing", "c")])), Ok(1));
        // One that was alone: the order decides among those there are now.
        let want = kept(under("Billing", "a"), &[]);
        assert_eq!(choose(&want, &found(&[under("Shipping", "a"), under("Billing", "c")])), Ok(1));
        assert_eq!(choose(&want, &found(&[under("Shipping", "x"), under("Profile", "a")])), Ok(1));
        assert_eq!(choose(&want, &found(&[under("Shipping", "x"), under("Profile", "y")])), Err(Not::Several(2)));
        // Two things that only tell together.
        let of = |heading: &str, form: &str| Traits { heading: Some(heading.into()), form: Some(form.into()), ..button("Save") };
        let want = kept(of("A", "1"), &[of("A", "2"), of("B", "1")]);
        assert_eq!(want.apart, [By::Form, By::Heading]);
    }

    #[test]
    fn one_without_a_name_is_found_by_what_marks_it() {
        assert!(Element::of(&Seen { it: button(""), others: vec![], place: (1, 1) }).is_err());
        let field = |field: &str| Traits { kind: ElementKind::Field, field: Some(field.into()), ..button("") };
        let want = kept(field("q"), &[]);
        assert_eq!(choose(&want, &found(&[field("z")])), Err(Not::None));
        assert_eq!(choose(&want, &found(&[field("z"), field("q")])), Ok(1));
    }

    #[test]
    fn a_form_or_a_link_that_goes_elsewhere_is_not_followed() {
        let to = |to: &str| Traits { sends: Some(Sends { to: to.into(), method: "post".into() }), ..button("Pay") };
        let want = kept(to("https://a.test"), &[]);
        assert_eq!(choose(&want, &found(&[to("https://a.test")])), Ok(0));
        assert!(matches!(choose(&want, &found(&[to("https://b.test")])), Err(Not::Elsewhere { is, .. }) if is == "https://b.test (post)"));
        assert!(matches!(choose(&want, &found(&[button("Pay")])), Err(Not::Elsewhere { .. })));
        let link = |to: &str| Traits { kind: ElementKind::Link, link: Some(to.into()), ..button("Pay") };
        assert!(matches!(choose(&kept(link("https://a.test"), &[]), &found(&[link("https://b.test")])), Err(Not::Elsewhere { .. })));
    }

    #[test]
    fn the_nearest_come_in_a_fixed_order() {
        let want = kept(Traits { id: Some("pay".into()), ..button("Pay order") }, &[]);
        let mut sought = found(&[]);
        let id = |mut t: Traits, n| {
            t.number = Some(n);
            t
        };
        sought.near = vec![id(button("Order all"), 1), id(button("Help"), 2), id(Traits { id: Some("pay".into()), ..button("Buy") }, 3), id(Traits { kind: ElementKind::Link, ..button("Pay order") }, 4)];
        let near: Vec<_> = nearest(&want, &sought).iter().map(|t| t.number.unwrap()).collect();
        assert_eq!(near, [4, 3, 1]);
        assert_eq!(line(&row(id(button("Buy"), 3), &["8841"])), "e3 button “Buy”, row “8841”");
    }
}
