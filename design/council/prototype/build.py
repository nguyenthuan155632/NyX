#!/usr/bin/env python3
"""Puts the parts into index.html (the live one) and states.html (still pictures). Each needs nothing else."""
import pathlib
here = pathlib.Path(__file__).parent
read = lambda *names: "".join((here / n).read_text() for n in names)
page = lambda title, css, body, js: f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title><style>{css}</style></head>
<body>{body}<script>{js}</script></body></html>
"""
sw = lambda *b: '<div class="sw">' + "".join(f'<button data-do="{a}">{t}</button>' for t, a in b) + "</div>"
live = f"""<nav id="rail" aria-label="Prototype"><h1>NyX Council</h1><p>A simulation. What the agents say is written in this file. No model, no network, nothing is kept.</p>
<div class="lab">Journeys</div>{sw(("A Debate", "journey:A"), ("B Ideas", "journey:B"), ("C Build", "journey:C"))}
<div id="steps"></div>{sw(("Start again", "reset"), ("Normal speed", "speed"))}
<div class="lab">Trouble</div>{sw(("Codex ends", "lose:b"), ("NyX restarts", "restart"))}
<div class="lab">Something changes</div>{sw(("The objective", "goal"), ("main moves on", "moved:else"), ("… in our files", "moved:ours"), ("… is rewritten", "moved:rewritten"), ("Land elsewhere", "retarget"), ("Codex not verified", "sure:b"))}
<div class="lab">Look</div>{sw(("Phone", "toggle:phone"), ("Narrow", "toggle:narrow"), ("Light", "toggle:light"), ("Less motion", "toggle:calm"))}
<div id="events"></div><p><a href="states.html">All states as still pictures</a></p></nav>
<main id="main"><div id="fit"><div id="stage"></div></div></main>"""
still = """<nav id="rail" aria-label="States"><h1>NyX Council</h1><p>Every state, as a picture with notes. <a href="index.html" style="color:var(--blue)">To the live prototype</a></p>
<div class="sw"><button data-set="light" aria-pressed="false">Light</button><button data-set="calm" aria-pressed="false">Less motion</button><button data-set="nopins" aria-pressed="true">Numbers</button></div><div id="list"></div></nav>
<main id="main"><div id="fit"><div id="stage"></div></div><section id="notes" aria-live="polite"></section></main>"""
(here / "index.html").write_text(page("NyX Council prototype", read("style.css", "live/live.css"), live, read("threads.js", "live/sim.js", "live/memory.js", "live/script.js", "live/app.js")))
(here / "states.html").write_text(page("NyX Council states", read("style.css"), still, read("threads.js", "states/data.js", "states/scenes.js", "states/main.js")))
