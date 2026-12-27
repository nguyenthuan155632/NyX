"""Draw the symbols straight from their geometry to PNGs in specimen/."""
import pathlib

from PIL import Image, ImageDraw

from nomark.metrics import BOLD, REGULAR
from nomark.symbols import build

BG, INK, GRID = (24, 24, 27), (232, 230, 224), (52, 52, 60)
HERE = pathlib.Path(__file__).parent / "specimen"
SS = 3


def render(rows, glyphs, px, path, grid=True, pad=12):
    """px: height of one cell in pixels; rows: strings, one cell per character."""
    s = px * SS / 1200
    cw, ch = 600 * s, 1200 * s
    n = max(map(len, rows))
    mask = Image.new("L", (round(n*cw) + 2*pad*SS, round(len(rows)*ch) + 2*pad*SS), 0)
    d = ImageDraw.Draw(mask)
    for j, row in enumerate(rows):
        for i, c in enumerate(row):
            g = glyphs.get(ord(c))
            if g is None:
                assert c == " ", hex(ord(c))
                continue
            ox, oy = pad*SS + i*cw, pad*SS + j*ch + 950*s
            to = lambda ps: [(ox + x*s, oy - y*s) for x, y in ps]
            polys = sorted(getattr(g.geom, "geoms", [g.geom]), key=lambda p: -p.area)
            for p in polys:
                if p.is_empty:
                    continue
                d.polygon(to(p.exterior.coords), fill=255)
                for h in p.interiors:
                    d.polygon(to(h.coords), fill=0)
    size = (mask.width // SS, mask.height // SS)
    mask = mask.resize(size, Image.LANCZOS)
    img = Image.new("RGB", size, BG)
    if grid:
        d = ImageDraw.Draw(img)
        for i in range(n + 1):
            d.line([(pad + i*px/2, pad), (pad + i*px/2, size[1]-pad)], fill=GRID)
        for j in range(len(rows) + 1):
            d.line([(pad, pad + j*px), (size[0]-pad, pad + j*px)], fill=GRID)
    img.paste(Image.new("RGB", size, INK), (0, 0), mask)
    img.save(path)


SCENE = [
    "╭──────╮ ┏━━━━┓ ╔════╗ ┌──┬──┐ ╒══╤══╕ ╓──╥──╖ ┍━┯━┑ ┎─┰─┒",
    "│ ✻ ✽  │ ┃ ▬▬ ┃ ║ ▬▬ ║ │  │  │ │  │  │ ║  ║  ║ │ │ │ ┃ ┃ ┃",
    "│  ◆   │ ┣━━━━┫ ╠════╣ ├──┼──┤ ╞══╪══╡ ╟──╫──╢ ┝━┿━┥ ┠─╂─┨",
    "│      │ ┃    ┃ ║    ║ │  │  │ │  │  │ ║  ║  ║ │ │ │ ┃ ┃ ┃",
    "╰──────╯ ┗━━━━┛ ╚═╩╦╩╝ └──┴──┘ ╘══╧══╛ ╙──╨──╜ ┕━┷━┙ ┖─┸─┚",
    "┄┄┄┅┅┅ ┈┈┈┉┉┉ ╌╌╌╍╍╍ ┆┇┊┋╎╏ ╱╲╳ ╴╵╶╷╸╹╺╻╼╽╾╿ ░░░▒▒▒▓▓▓███",
    "▁▂▃▄▅▆▇█ ▏▎▍▌▋▊▉█ ┆┇┊┋╎╏ ╲╱╳ ▖▗▘▙▚▛▜▝▞▟ ▀▔▐▕ ░░░▒▒▒▓▓▓███",
    " ✢✳✶✻✽  ✢ ✳ ✶ ✻ ✽ ✱✲✴✷✸✹✺❋✦✧  ⣿⣿⣿⡇⢸⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏⣀⣤⣶⣿⣷⣦⣄",
    "╬╬╬ ╠╬╣ ╪╫ ╒╓╕╖ ╘╙╛╜ ╞╟╡╢ ╤╥╧╨   ⣿⣿⣿⡇⢸",
]
TALK = [
    "✻ ▬▬▬▬▬▬▬ ▬▬ ▬▬▬▬▬▬",
    "",
    "⏺ ▬▬▬▬(▬▬▬ ▬▬▬▬)".replace("(", " ").replace(")", " "),
    "  ⎿  ▬▬▬▬ ▬▬▬ ▬▬ ✓",
    "     ▬▬▬▬▬ ▬▬ ✗ → ▬▬▬",
    "",
    "⏺ ▬▬▬▬▬▬ ▬▬▬",
    "  ⎿  ☒ ▬▬▬▬ ▬▬▬▬",
    "     ☐ ▬▬▬ ▬▬ ▬▬▬▬",
    "",
    "✽ ▬▬▬▬▬▬▬⋯  ↑ ▬▬ ▬▬▬ ⋅ ▬▬▬ ▬▬",
    "",
    "╭──────────────────────────────╮",
    "│ ❯ ▬▬▬▬▬▬ ▬▬▬                 │",
    "╰──────────────────────────────╯",
    "  ⏵⏵ ▬▬▬▬▬▬ ▬▬▬▬▬  ⏸ ▬▬▬▬  ⇧⇥  ",
]

ICONS = "\uf001\uf017\uf019\uf03e\uf108\U000f0219\U000f0c8b"
CHIP = ["\ue0b6███\ue0b4 " + " ".join(ICONS) + " \ue0b7\ue0b5"]


def main():
    for style, m in (("regular", REGULAR), ("bold", BOLD)):
        g = build(m)
        skip = lambda c: 0x2500 <= c < 0x25A0 or 0x2800 <= c < 0x2900
        cps = [chr(c) for c in g if not skip(c)]
        render(["".join(cps[i:i+22]) for i in range(0, len(cps), 22)], g, 128,
               HERE / f"symbols-chart-{style}.png")
        render(SCENE, g, 56, HERE / f"symbols-boxes-{style}.png")
        render(TALK, g, 44, HERE / f"symbols-talk-{style}.png", grid=False)
        render(TALK, g, 20, HERE / f"symbols-small-{style}.png", grid=False)
        render(["✢✳✶✻✽⏺⎿❯⏵⏸"], g, 280, HERE / f"symbols-stars-{style}.png")
        render(CHIP, g, 150, HERE / f"symbols-prompt-{style}.png")
        for px in (20, 14):         # font sizes: the cell is 1.2 times as high
            render(CHIP, g, px * 1.2, HERE / f"symbols-prompt-{style}-{px}.png", grid=False)
        areas = [round(g[c].geom.area) for c in (0x2722, 0x2733, 0x2736, 0x273B, 0x273D)]
        assert areas == sorted(areas), areas
        print(style, len(g), "codepoints; star mass", areas)


if __name__ == "__main__":
    main()
