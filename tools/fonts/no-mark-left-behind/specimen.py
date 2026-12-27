"""Render the built fonts into specimen/ and check them.

    .venv/bin/python specimen.py            all sheets and checks
    .venv/bin/python specimen.py check      the checks only
"""
import io
import sys
import unicodedata
from pathlib import Path

import uharfbuzz as hb
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

from build import PS_FAMILY
from nomark import letters
from nomark.marks import COMBINING

ROOT = Path(__file__).parent
DIST, OUT = ROOT / "dist", ROOT / "specimen"
STYLES = ["Regular", "Bold", "Italic", "BoldItalic"]
BG, FG, DIM = (24, 24, 28), (232, 230, 225), (140, 137, 132)
CLAY, GREEN, BLUE = (217, 119, 87), (120, 190, 120), (150, 170, 240)

VIET = [
    "Tiếng Việt: Ầ Ấ Ẩ Ẫ Ậ Ằ Ắ Ẳ Ẵ Ặ",
    "Ề Ế Ể Ễ Ệ Ồ Ố Ổ Ỗ Ộ Ờ Ớ Ở Ỡ Ợ",
    "Ừ Ứ Ử Ữ Ự Ỳ Ý Ỷ Ỹ Ỵ À Á Ả Ã Ạ Đ",
    "Ì Í Ỉ Ĩ Ị Ò Ó Ỏ Õ Ọ Ù Ú Ủ Ũ Ụ Ê Ô",
    "ầ ấ ẩ ẫ ậ ằ ắ ẳ ẵ ặ à á ả ã ạ â ă",
    "ề ế ể ễ ệ ồ ố ổ ỗ ộ ờ ớ ở ỡ ợ ơ ư",
    "ừ ứ ử ữ ự ỳ ý ỷ ỹ ỵ ì í ỉ ĩ ị đ ê",
    "Đường xưa mây trắng, những người",
    "thợ sửa lỗi lúc nửa đêm.",
]
CODE = [
    "The quick brown fox jumps over",
    "the lazy dog 0123456789",
    "fn main() { let x: Vec<u8> =",
    "  vec![0; 1usize << 10]; } // O0 Il1|",
    "`'\" ~-_=+* {}[]()<> #%&@$^\\/ ?!.,:;",
    "a->b => c != d == e <= f && g || !h",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    "abcdefghijklmnopqrstuvwxyz",
    "“Quote” ‘x’ «a» … – — • © ® ₫ € £ ¥ ½ ß æ",
]
TIGHT = [
    "gyjpq ẤẦẨẪẬ gyjpq ỲÝỶỸỴ",
    "ẮẰẲẴẶ gyjpq ỐỒỔỖỘ gyjpq",
    "gyjpq ẾỀỂỄỆ gyjpq ỚỜỞỠỢ",
    "ỨỪỬỮỰ gyjpq ẤẦẨẪẬ gyjpq",
    "gyjpq ỐỒỔỖỘ gyjpq ẮẰẲẴẶ",
]
W = 66


def boxed(text):
    return [("│ ", DIM), (text.ljust(W - 4), FG), (" │", DIM)]


# a terminal session: every row is a list of (text, colour[, style])
SESSION = [
    [("╭" + "─" * (W - 2) + "╮", DIM)],
    boxed("✻ Welcome back! Chào mừng bạn trở lại"),
    boxed("  ~/projects/chợ-nổi  ·  main"),
    [("╰" + "─" * (W - 2) + "╯", DIM)],
    [],
    [("❯ ", CLAY), ("Sửa lỗi hiển thị dấu tiếng Việt trong bảng giá", FG)],
    [],
    [("⏺ ", FG), ("Để tôi đọc tệp trước, rồi chạy lại những bài kiểm thử.", FG)],
    [],
    [("⏺ ", GREEN), ("Read", FG, "Bold"), ("(src/price_table.rs)", FG)],
    [("  ⎿  ", DIM), ("Read 128 lines (ctrl+o to expand)", DIM)],
    [],
    [("⏺ ", GREEN), ("Update", FG, "Bold"), ("(src/price_table.rs)", FG)],
    [("  ⎿  ", DIM), ("Added 2 lines, removed 1 line", DIM)],
    [("     41 ", DIM), ("-  let w = name.len();", CLAY)],
    [("     41 ", DIM), ("+  let w = name.graphemes(true).count(); // Ễ = 1", GREEN)],
    [],
    [("⏺ ", FG), ("Đã sửa: ", FG, "Bold"), ("cột “Phở Hà Nội” giờ thẳng hàng với 55.000 ₫.", FG)],
    [("  All 24 tests pass; the width now counts letters, not bytes.", FG)],
    [("  Ghi chú: ", DIM, "Italic"), ("chữ nghiêng cũng giữ đủ dấu.", DIM, "Italic")],
    [],
    [("✶ ", CLAY), ("Đang nghĩ… (12s · ↑ 1.4k tokens · esc to interrupt)", CLAY)],
    [("╭" + "─" * (W - 2) + "╮", DIM)],
    boxed("❯ Tiếp tục với bước kế tiếp, cảm ơn nhé█"),
    [("╰" + "─" * (W - 2) + "╯", DIM)],
    [("  ⏵⏵ accept edits on (shift+tab to cycle)", BLUE)],
]


def font(style, px):
    return ImageFont.truetype(str(DIST / f"{PS_FAMILY}-{style}.ttf"), px, layout_engine=ImageFont.Layout.BASIC)


def sheet(rows, style, px, leading, name):
    """One glyph per cell, as a terminal does. Leading 1.2 is the font's own."""
    fonts = {}
    rows = [[(r, FG)] if isinstance(r, str) else r for r in rows]
    step = round(px * leading)
    cols = max(sum(len(run[0]) for run in r) for r in rows)
    im = Image.new("RGB", (round(cols * px * .6) + 2 * px, step * len(rows) + 2 * px), BG)
    d = ImageDraw.Draw(im)
    for i, row in enumerate(rows):
        y = round(px + i * step + (step - px * 1.2) / 2 + px * .95)
        j = 0
        for text, colour, *own in row:
            s = own[0] if own else style
            f = fonts.setdefault(s, font(s, px))
            for ch in text:
                d.text((px + j * px * .6, y), ch, font=f, fill=colour, anchor="ls")
                j += 1
    im.save(OUT / name)


def sheets():
    OUT.mkdir(exist_ok=True)
    for style in STYLES[:2]:
        for px in (14, 20, 64):
            sheet(VIET, style, px, 1.3, f"{style.lower()}-{px}-viet.png")
            sheet(CODE, style, px, 1.3, f"{style.lower()}-{px}-code.png")
            sheet(TIGHT, style, px, 1.2, f"{style.lower()}-{px}-tight.png")
    for style in STYLES[2:]:
        sheet(VIET + CODE, style, 32, 1.3, f"{style.lower()}-32.png")
    for px in (14, 20):
        sheet(SESSION, "Regular", px, 1.2, f"session-{px}.png")


def shape(hbfont, text):
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(hbfont, buf)
    return [(hbfont.glyph_to_string(i.codepoint), p.x_advance) for i, p in zip(buf.glyph_infos, buf.glyph_positions)]


def hbfont_of(tt):
    b = io.BytesIO()
    tt.save(b)
    return hb.Font(hb.Face(b.getvalue()))


def check_style(style):
    path = DIST / f"{PS_FAMILY}-{style}.ttf"
    tt = TTFont(path)
    cmap, glyf, hmtx = dict(tt.getBestCmap()), tt["glyf"], tt["hmtx"]
    missing = letters.required() - set(cmap)
    assert not missing, sorted(map(hex, missing))

    zero = {cmap[c] for c in COMBINING}
    mine = {cmap[c] for c in letters.required()}
    wide = []
    for n in tt.getGlyphOrder():
        assert hmtx[n][0] == (0 if n in zero else 600), (n, hmtx[n])
        g = glyf[n]
        if not g.numberOfContours:
            continue
        # letters keep 15 units clear and stay between the sides of the cell, slanted
        # or not; box drawing may fill the cell to its edge
        top, bottom = (935, -235) if n in mine else (950, -250)
        assert g.yMax <= top and g.yMin >= bottom, (style, n, g.yMin, g.yMax)
        if n in mine and n not in zero and (g.xMin < 0 or g.xMax > 600):
            wide.append((n, g.xMin, g.xMax))
    assert not wide, (style, wide)

    # decomposed text: once as shipped, once with the precomposed letters taken
    # out of cmap so that only our own ccmp feature can put them together
    plain = hb.Font(hb.Face(hb.Blob.from_file_path(str(path))))
    accents = [c for c in letters.VIET + letters.LATIN1 if len(unicodedata.normalize("NFD", c)) > 1]
    for table in tt["cmap"].tables:
        for c in accents:
            table.cmap.pop(ord(c), None)
    bare = hbfont_of(tt)
    for c in accents:
        want = [(cmap[ord(c)], 600)]
        for f in (plain, bare):
            got = shape(f, unicodedata.normalize("NFD", c))
            assert got == want, (style, c, got)
    word = "Tiếng Việt những người thợ sửa lỗi"
    assert len(shape(bare, unicodedata.normalize("NFD", word))) == len(word)
    print(f"{style}: cmap, advances, bounds, {len(accents)} decomposed letters OK")


if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        sheets()
    for s in STYLES:
        check_style(s)
