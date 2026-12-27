package dev.nyx.android.terminal

import dev.nyx.android.design.Glyph

/** The icons only the terminal uses. */
object TerminalGlyphs {
    val More = Glyph(24f, 1.7f) {
        circle(12f, 5.5f, 0.9f)
        circle(12f, 12f, 0.9f)
        circle(12f, 18.5f, 0.9f)
    }
    val Paste = Glyph(24f, 1.7f) {
        box(5f, 5f, 14f, 15.5f, 2.5f)
        line("M9 3.5 h6 v3 H9 z")
    }
    val Speak = Glyph(24f, 1.7f) {
        box(9f, 3.5f, 6f, 11f, 3f)
        line("M5.5 11.5 a6.5 6.5 0 0 0 13 0 M12 18 v3")
    }
    val Copy = Glyph(24f, 1.7f) {
        box(8.5f, 8.5f, 11f, 11f, 2.5f)
        line("M15.5 5.5 H6 A1.5 1.5 0 0 0 4.5 7 v9")
    }
    val TextSize = Glyph(24f, 1.7f) {
        line("M4 18 L9 6 l5 12 M5.7 14 h6.6 M15.5 18 l2.7 -7 l2.8 7 M16.5 15.5 h3.5")
    }
    val SplitRight = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        line("M12 5 v14")
    }
    val SplitDown = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        line("M3.5 12 h17")
    }
    val Close = Glyph(24f, 1.7f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }
    val Prompt = Glyph(24f, 1.7f) { line("M5 7 l5 5 l-5 5 M12.5 18 H19") }
    val Offline = Glyph(24f, 1.7f) {
        line("M4 4 l16 16 M8.5 14.5 a5 5 0 0 1 6 -0.6 M5 11 a10 10 0 0 1 3 -2")
        line("M19 11 a10 10 0 0 0 -7 -2.8 M12 18.5 h0.01")
    }

    /** Not in the design: leads back to the newest output. */
    val ToBottom = Glyph(24f, 1.7f) { line("M12 5 v13 M6 12.5 l6 6 l6 -6") }
}
