use super::*;

// Palette.
pub(super) const VIOLET: u32 = 0xB79CFF;
pub(super) const MINT: u32 = 0x7FD6B0;
const TEAL: u32 = 0x7FE3E0;
pub(super) const ORANGE: u32 = 0xFF9E64;
pub(super) const YELLOW: u32 = 0xF0C674;
pub(super) const BLUE: u32 = 0x7FB2FF;
pub(super) const MUTED: u32 = 0x8D93A3;
pub(super) const CORAL: u32 = 0xFF8B7A;

#[derive(Clone, Copy)]
enum Fg {
    /// Keep the colour of the enclosing scope.
    Inherit,
    /// Back to the default text colour.
    Default,
    Rgb(u32),
}

use Fg::{Default as Plain, Inherit, Rgb};

/// Scope selectors and their look. The more specific selector wins, as in any syntect theme.
const RULES: &[(&str, Fg, bool, bool)] = &[
    // Keywords, storage, control.
    (
        "keyword, storage, keyword.declaration, variable.language",
        Rgb(VIOLET),
        false,
        false,
    ),
    // Operators read as plain text, word operators as keywords.
    (
        "keyword.operator, punctuation.separator.annotation, keyword.operator.type",
        Plain,
        false,
        false,
    ),
    (
        "keyword.operator.word, keyword.operator.new, keyword.operator.expression, keyword.operator.logical.python, \
         keyword.operator.wordlike, keyword.operator.sizeof, keyword.operator.delete, keyword.operator.alignof, \
         keyword.operator.cast, keyword.operator.of, keyword.operator.in",
        Rgb(VIOLET),
        false,
        false,
    ),
    // Types: storage.type names a type only in grammars that keep keywords apart.
    (
        "entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.union, \
         entity.name.trait, entity.name.interface, entity.name.impl, entity.other.inherited-class, \
         support.type, support.class, storage.type.primitive, storage.type.go, entity.name.table, \
         storage.type.object, storage.type.generic, storage.type.cs, storage.type.built-in",
        Rgb(YELLOW),
        false,
        false,
    ),
    ("storage.type.keyword", Rgb(VIOLET), false, false),
    // Functions and macros.
    (
        "entity.name.function, support.function, variable.function, support.macro, entity.name.macro, \
         meta.function-call.identifier, support.type.property-name",
        Rgb(BLUE),
        false,
        false,
    ),
    // Literals.
    ("string, markup.raw", Rgb(MINT), false, false),
    (
        "constant.character.escape, constant.other.placeholder, string.regexp, source.regexp, \
         string.regexp keyword, string.regexp constant.character, string.regexp constant.other, string.regexp punctuation, \
         source.regexp keyword, source.regexp constant.character, source.regexp constant.other, source.regexp punctuation",
        Rgb(TEAL),
        false,
        false,
    ),
    (
        "constant.numeric, constant.language, constant.character, constant.other, support.constant, \
         keyword.other.unit, entity.name.constant, variable.other.constant.rust",
        Rgb(ORANGE),
        false,
        false,
    ),
    // Code inside strings and fences goes back to normal colours.
    (
        "meta.template.expression, meta.interpolation, meta.embedded, string meta.embedded, \
         markup.raw.code-fence source, markup.raw.block source, meta.string.interpolation",
        Plain,
        false,
        false,
    ),
    // Comments last among the plain ones, so they win at equal depth.
    (
        "comment, punctuation.definition.comment",
        Rgb(MUTED),
        false,
        true,
    ),
    // Markup.
    (
        "markup.heading, entity.name.section, punctuation.definition.heading",
        Rgb(BLUE),
        true,
        false,
    ),
    ("markup.bold", Inherit, true, false),
    ("markup.italic", Inherit, false, true),
    (
        "markup.bold markup.italic, markup.italic markup.bold",
        Inherit,
        true,
        true,
    ),
    (
        "markup.underline.link, meta.link, string.other.link, constant.other.reference.link, meta.image",
        Rgb(BLUE),
        false,
        false,
    ),
    (
        "punctuation.definition.list_item, markup.list.numbered.bullet, punctuation.definition.list.begin, \
         punctuation.definition.list",
        Rgb(VIOLET),
        false,
        false,
    ),
    ("markup.quote", Rgb(MUTED), false, true),
    // Tags and attributes.
    ("entity.name.tag", Rgb(VIOLET), false, false),
    ("entity.other.attribute-name", Rgb(YELLOW), false, false),
    // Keys in data files.
    (
        "entity.name.tag.yaml, entity.name.tag.toml, meta.mapping.key string, entity.name.key, meta.mapping.key.toml",
        Rgb(BLUE),
        false,
        false,
    ),
    // Diffs.
    ("markup.inserted", Rgb(MINT), false, false),
    ("markup.deleted", Rgb(CORAL), false, false),
    ("markup.changed", Rgb(ORANGE), false, false),
    (
        "meta.diff, meta.header.from-file.diff, meta.header.to-file.diff, meta.range.unified.diff",
        Rgb(VIOLET),
        false,
        false,
    ),
];

/// Foreground of unstyled text. Spans never carry it; it comes back as `fg: None`.
pub(super) const DEFAULT_FG: Color = Color {
    r: 0xD8,
    g: 0xDE,
    b: 0xE9,
    a: 0xFF,
};

fn rgb(c: u32) -> Color {
    Color {
        r: (c >> 16) as u8,
        g: (c >> 8) as u8,
        b: c as u8,
        a: 0xFF,
    }
}

/// The theme built from `RULES`. It has no background colours.
pub fn theme() -> Theme {
    let scopes = RULES
        .iter()
        .map(|&(sel, fg, bold, italic)| {
            let mut font = FontStyle::empty();
            if bold {
                font |= FontStyle::BOLD;
            }
            if italic {
                font |= FontStyle::ITALIC;
            }
            ThemeItem {
                scope: ScopeSelectors::from_str(sel).expect("scope selector"),
                style: StyleModifier {
                    foreground: match fg {
                        Inherit => None,
                        Plain => Some(DEFAULT_FG),
                        Rgb(c) => Some(rgb(c)),
                    },
                    background: None,
                    font_style: Some(font),
                },
            }
        })
        .collect();
    Theme {
        name: Some("NyX".into()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(DEFAULT_FG),
            ..ThemeSettings::default()
        },
        scopes,
    }
}
