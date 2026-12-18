#!/usr/bin/env python3
"""Generate src/unicode/tables.rs for nyx-vt from the Unicode Character Database.

Usage:
    gen_unicode.py UCD_DIR [-o OUTPUT]
    gen_unicode.py --download UCD_DIR [-o OUTPUT]

UCD_DIR is a directory laid out like https://www.unicode.org/Public/16.0.0/ucd/
(only the files listed in UCD_FILES are needed). With --download the files
are fetched into UCD_DIR first; files that already exist are not fetched
again. The UCD files themselves are never part of the crate.

The output defaults to ../src/unicode/tables.rs relative to this script.

Only the Python 3 standard library is used.

Width model
-----------
The terminal cares about one number per code point: how many cells it
occupies when printed on its own (no grapheme clustering). The rules below
follow UAX #11 (East Asian Width) for the wide/narrow split and UAX #44
properties for the zero-width set. They are tuned to agree with the width
model that xterm-compatible terminals built on the common Rust width crate
use, because nyx-vt is differentially tested against such a terminal. The
rules are applied in order; the first rule that matches decides the width.

  R1  General_Category Cc (C0 controls, DEL, C1 controls) -> 0.
      The parser never prints these; 0 makes that explicit and lets callers
      treat "not printable" and "takes no cells" alike.
  R2  A short list of characters that the zero-width rules below would
      catch but that are drawn as visible spacing glyphs -> 1.
      See NARROW_OVERRIDES.
  R3  A short list of characters that render as two cells even though
      East_Asian_Width says otherwise -> 2. See WIDE_OVERRIDES.
  R4  Zero width -> 0:
        a. Default_Ignorable_Code_Point (covers ZWSP, ZWNJ, ZWJ, word
           joiner, bidi controls, variation selectors, tag characters,
           soft hyphen, the Hangul fillers U+3164 / U+FFA0, and the
           reserved default-ignorable ranges so future assignments there
           stay invisible).
        b. Grapheme_Extend (all Mn and Me, plus a few Mc, ZWNJ, the
           halfwidth sound marks...). These attach to the preceding
           character. The emoji modifiers U+1F3FB..U+1F3FF are not
           Grapheme_Extend (UAX #29 extends clusters with them through a
           separate rule), so on their own they are wide swatches (R5).
        c. Hangul_Syllable_Type V or T: conjoining medial vowels and final
           consonants. A leading consonant (L) occupies the two cells of
           the syllable block; V and T compose into it.
        d. Grapheme_Cluster_Break=Prepend that is not a
           Prepended_Concatenation_Mark: these attach to the following
           character.
        e. A few Prepended_Concatenation_Marks that are written over the
           following digits rather than as a sign in front of or around
           them. See ZERO_PCM. The other concatenation marks
           (U+0600..U+0604, U+06DD, U+110BD, U+110CD) keep width 1,
           because they are drawn as a sign of their own that the digits
           sit inside or next to.
        f. ZERO_EXTRA: individual characters documented below.
  R5  East_Asian_Width F or W -> 2. EastAsianWidth.txt also assigns W
      by default to the unassigned code points of the CJK ideograph blocks
      and of planes 2 and 3 (its @missing lines), so reserved ideograph
      space is already wide. Emoji_Presentation characters are W in
      Unicode 9.0+ except for the regional indicators, which stay narrow
      because a lone regional indicator renders as a narrow letter and a
      pair is a grapheme-level concern.
  R6  Everything else (including all other unassigned code points and the
      private use areas) -> 1.

Tables emitted
--------------
WIDTH: two-stage lookup. Stage 1 maps each 256-code-point block of
0..=0x10FFFF to a deduplicated stage-2 block; a stage-2 block packs the
256 widths at 2 bits each (64 bytes).

PROPS: the same shape, holding two flag bits per code point:
bit 0 = Emoji_Presentation, bit 1 = Extended_Pictographic.
"""

import argparse
import os
import re
import sys
import urllib.request

UNICODE_VERSION = (16, 0, 0)
BASE_URL = "https://www.unicode.org/Public/%d.%d.%d/ucd/" % UNICODE_VERSION

UCD_FILES = [
    "UnicodeData.txt",
    "EastAsianWidth.txt",
    "DerivedCoreProperties.txt",
    "PropList.txt",
    "HangulSyllableType.txt",
    "auxiliary/GraphemeBreakProperty.txt",
    "emoji/emoji-data.txt",
]

MAX_CP = 0x10FFFF
NUM_CP = MAX_CP + 1
BLOCK_BITS = 8
BLOCK_SIZE = 1 << BLOCK_BITS

# R2: characters that the zero-width rules would catch but that terminals
# draw as ordinary spacing glyphs.
NARROW_OVERRIDES = {
    # TIFINAGH CONSONANT JOINER is Mn, but outside of a consonant ligature
    # it is displayed as a visible spacing mark.
    0x2D7F: "Tifinagh consonant joiner is shown as a visible mark",
    # The halfwidth katakana (semi-)voiced sound marks are Grapheme_Extend
    # (for collation) but are separate halfwidth spacing characters in
    # legacy encodings and in every terminal font.
    0xFF9E: "halfwidth katakana voiced sound mark is a spacing glyph",
    0xFF9F: "halfwidth katakana semi-voiced sound mark is a spacing glyph",
}

# R3: characters that occupy two cells despite their East_Asian_Width.
WIDE_OVERRIDES = {
    # HANGUL CHOSEONG FILLER stands in for a missing leading consonant and
    # so takes the full two-cell syllable width (it is EAW=W already, but
    # it is also Default_Ignorable, which must not win).
    0x115F: "Hangul choseong filler takes the syllable's two cells",
    # KHMER INDEPENDENT VOWEL QAA is drawn as a two-part glyph that is
    # visually a ligature of two letters.
    0x17A4: "Khmer independent vowel QAA is a two-letter-wide glyph",
    # KHMER SIGN BEYYAL is an abbreviation drawn about three letters wide.
    # Terminal cells are at most double width, so it is capped at 2, which
    # is also how a terminal treats any width above 1.
    0x17D8: "Khmer sign beyyal is about three letters wide, capped at 2",
}

# R4e: Prepended_Concatenation_Marks that sit above the digits that follow
# them instead of extending under or around them, so they take no cell.
ZERO_PCM = {
    0x0605: "ARABIC NUMBER MARK ABOVE",
    0x070F: "SYRIAC ABBREVIATION MARK (drawn as an overline)",
    0x0890: "ARABIC POUND MARK ABOVE",
    0x0891: "ARABIC PIASTRE MARK ABOVE",
    0x08E2: "ARABIC DISPUTED END OF AYAH (drawn above the digits)",
}

# R4f: other single characters with no cell of their own.
ZERO_EXTRA = {
    # DEVANAGARI CARET is an insertion mark written below the line between
    # two letters; it does not advance.
    0xA8FA: "Devanagari caret is placed between letters, not after them",
}


def fetch(ucd_dir):
    for name in UCD_FILES:
        dest = os.path.join(ucd_dir, name)
        if os.path.exists(dest):
            continue
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        url = BASE_URL + name
        print("downloading", url, file=sys.stderr)
        with urllib.request.urlopen(url) as resp:
            data = resp.read()
        tmp = dest + ".part"
        with open(tmp, "wb") as f:
            f.write(data)
        os.replace(tmp, dest)


def read_lines(ucd_dir, name):
    with open(os.path.join(ucd_dir, name), encoding="utf-8") as f:
        return f.read().splitlines()


def parse_range(text):
    text = text.strip()
    if ".." in text:
        lo, hi = text.split("..")
        return int(lo, 16), int(hi, 16)
    cp = int(text, 16)
    return cp, cp


def parse_prop_file(ucd_dir, name):
    """Parse a `range ; value [; value...] # comment` file.

    Returns (explicit, missing): explicit is a list of (lo, hi, fields) and
    missing is the same for `# @missing:` default lines, in file order.
    """
    explicit = []
    missing = []
    for line in read_lines(ucd_dir, name):
        m = re.match(r"#\s*@missing:\s*(.*)", line)
        if m:
            fields = [f.strip() for f in m.group(1).split("#")[0].split(";")]
            lo, hi = parse_range(fields[0])
            missing.append((lo, hi, fields[1:]))
            continue
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        fields = [f.strip() for f in line.split(";")]
        lo, hi = parse_range(fields[0])
        explicit.append((lo, hi, fields[1:]))
    return explicit, missing


def binary_property(ucd_dir, name, prop):
    out = bytearray(NUM_CP)
    explicit, _ = parse_prop_file(ucd_dir, name)
    found = False
    for lo, hi, fields in explicit:
        if fields[0] == prop:
            found = True
            out[lo : hi + 1] = b"\x01" * (hi - lo + 1)
    if not found:
        raise SystemExit("property %s not found in %s" % (prop, name))
    return out


def enumerated_property(ucd_dir, name, default):
    """Values per code point, applying @missing lines then explicit lines."""
    out = [default] * NUM_CP
    explicit, missing = parse_prop_file(ucd_dir, name)
    for lo, hi, fields in missing:
        for cp in range(lo, hi + 1):
            out[cp] = fields[0]
    for lo, hi, fields in explicit:
        for cp in range(lo, hi + 1):
            out[cp] = fields[0]
    return out


def general_category(ucd_dir):
    gc = ["Cn"] * NUM_CP
    first = None
    for line in read_lines(ucd_dir, "UnicodeData.txt"):
        if not line:
            continue
        fields = line.split(";")
        cp = int(fields[0], 16)
        name = fields[1]
        cat = fields[2]
        if name.endswith(", First>"):
            first = cp
            continue
        if name.endswith(", Last>"):
            for c in range(first, cp + 1):
                gc[c] = cat
            first = None
            continue
        gc[cp] = cat
    return gc


def check_version(ucd_dir):
    """Refuse to run on UCD files from another Unicode version."""
    want = "%d.%d.%d" % UNICODE_VERSION
    header = read_lines(ucd_dir, "DerivedCoreProperties.txt")[0]
    if want not in header:
        raise SystemExit("expected Unicode %s files, got header: %s" % (want, header))


def compute(ucd_dir):
    check_version(ucd_dir)
    gc = general_category(ucd_dir)
    eaw = enumerated_property(ucd_dir, "EastAsianWidth.txt", "N")
    hst = enumerated_property(ucd_dir, "HangulSyllableType.txt", "NA")
    gcb = enumerated_property(ucd_dir, "auxiliary/GraphemeBreakProperty.txt", "Other")
    di = binary_property(ucd_dir, "DerivedCoreProperties.txt", "Default_Ignorable_Code_Point")
    gext = binary_property(ucd_dir, "DerivedCoreProperties.txt", "Grapheme_Extend")
    pcm = binary_property(ucd_dir, "PropList.txt", "Prepended_Concatenation_Mark")
    epres = binary_property(ucd_dir, "emoji/emoji-data.txt", "Emoji_Presentation")
    extpict = binary_property(ucd_dir, "emoji/emoji-data.txt", "Extended_Pictographic")

    for cp in ZERO_PCM:
        assert pcm[cp], "U+%04X is not a Prepended_Concatenation_Mark" % cp

    # R5 relies on every Emoji_Presentation character other than the
    # regional indicators already being East_Asian_Width=W. Check it, so a
    # future UCD that breaks the assumption fails loudly instead of
    # producing narrow emoji.
    regional_indicators = range(0x1F1E6, 0x1F1FF + 1)
    for cp in range(NUM_CP):
        if epres[cp] and cp not in regional_indicators:
            assert eaw[cp] == "W", "U+%04X is Emoji_Presentation but not W" % cp

    width = bytearray(NUM_CP)
    for cp in range(NUM_CP):
        if gc[cp] == "Cc":  # R1
            w = 0
        elif cp in NARROW_OVERRIDES:  # R2
            w = 1
        elif cp in WIDE_OVERRIDES:  # R3
            w = 2
        elif (
            di[cp]  # R4a
            or gext[cp]  # R4b
            or hst[cp] in ("V", "T")  # R4c
            or (gcb[cp] == "Prepend" and not pcm[cp])  # R4d
            or cp in ZERO_PCM  # R4e
            or cp in ZERO_EXTRA  # R4f
        ):
            w = 0
        elif eaw[cp] in ("W", "F"):  # R5
            w = 2
        else:  # R6
            w = 1
        width[cp] = w

    props = bytearray(NUM_CP)
    for cp in range(NUM_CP):
        props[cp] = epres[cp] | (extpict[cp] << 1)

    return width, props


def pack_two_stage(values):
    """Split 2-bit values into deduplicated 256-entry blocks.

    Returns (stage1, blocks) where stage1[i] is the index of the packed
    64-byte block holding code points i*256 .. i*256+255.
    """
    stage1 = []
    blocks = []
    index_of = {}
    for start in range(0, NUM_CP, BLOCK_SIZE):
        packed = bytearray(BLOCK_SIZE // 4)
        for i in range(BLOCK_SIZE):
            v = values[start + i]
            assert 0 <= v <= 3
            packed[i >> 2] |= v << ((i & 3) * 2)
        key = bytes(packed)
        idx = index_of.get(key)
        if idx is None:
            idx = len(blocks)
            index_of[key] = idx
            blocks.append(key)
        stage1.append(idx)
    if len(blocks) > 256:
        raise SystemExit("too many distinct blocks for a u8 stage 1: %d" % len(blocks))
    return stage1, blocks


def fmt_bytes(values, indent, per_line=16):
    lines = []
    for i in range(0, len(values), per_line):
        chunk = values[i : i + per_line]
        lines.append(indent + ", ".join("0x%02x" % v for v in chunk) + ",")
    return "\n".join(lines)


def emit_table(out, name, what, stage1, blocks):
    out.append("/// Stage 1 of the %s table: stage-2 block index for each" % what)
    out.append("/// 256-code-point block of U+0000..=U+10FFFF.")
    out.append("pub(super) static %s_STAGE1: [u8; %d] = [" % (name, len(stage1)))
    out.append(fmt_bytes(stage1, "    "))
    out.append("];")
    out.append("")
    out.append("/// Stage 2 of the %s table: 256 code points per block, 2 bits" % what)
    out.append("/// each, the lowest bits holding the lowest code point. Each row of")
    out.append("/// 16 bytes covers 64 code points; formatting is left alone so rows")
    out.append("/// stay aligned to that.")
    out.append("#[rustfmt::skip]")
    out.append("pub(super) static %s_STAGE2: [[u8; 64]; %d] = [" % (name, len(blocks)))
    for b in blocks:
        out.append("    [")
        out.append(fmt_bytes(list(b), "        "))
        out.append("    ],")
    out.append("];")
    out.append("")


def render(width, props):
    w1, w2 = pack_two_stage(width)
    p1, p2 = pack_two_stage(props)
    out = []
    out.append("// Generated by tools/gen_unicode.py from Unicode %d.%d.%d. Do not edit." % UNICODE_VERSION)
    out.append("//")
    out.append("// Regenerate with:")
    out.append("//   python3 tools/gen_unicode.py --download /path/to/ucd")
    out.append("// See the script for the width rules these tables encode.")
    out.append("")
    out.append("/// Unicode version these tables were generated from.")
    out.append("pub(super) const UNICODE_VERSION: (u8, u8, u8) = (%d, %d, %d);" % UNICODE_VERSION)
    out.append("")
    emit_table(out, "WIDTH", "width (values 0, 1, 2)", w1, w2)
    emit_table(
        out,
        "PROPS",
        "emoji property (bit 0 Emoji_Presentation, bit 1 Extended_Pictographic)",
        p1,
        p2,
    )
    sizes = (len(w1), len(w2) * 64, len(p1), len(p2) * 64)
    return "\n".join(out), sizes


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("ucd_dir", nargs="?", help="directory holding the UCD files")
    ap.add_argument("--download", metavar="DIR", help="download the UCD files into DIR and use them")
    ap.add_argument("-o", "--output", help="output path for tables.rs")
    args = ap.parse_args()

    ucd_dir = args.download or args.ucd_dir
    if not ucd_dir:
        ap.error("give a UCD directory or --download DIR")
    if args.download:
        fetch(ucd_dir)

    output = args.output or os.path.normpath(
        os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "unicode", "tables.rs")
    )
    width, props = compute(ucd_dir)
    text, sizes = render(width, props)
    with open(output, "w", encoding="utf-8") as f:
        f.write(text)
    print(
        "wrote %s: width stage1 %d B + stage2 %d B, props stage1 %d B + stage2 %d B, total %d B"
        % ((output,) + sizes + (sum(sizes),)),
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
