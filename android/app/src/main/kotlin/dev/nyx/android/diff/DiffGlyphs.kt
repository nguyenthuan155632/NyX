package dev.nyx.android.diff

import dev.nyx.android.design.Glyph

/** The icons of these screens, from the design. */
object DiffGlyphs {
    val Folder = Glyph(24f, 1.7f) { line("M3.5 6.5 h6 l2 2.5 h9 v9.5 h-17 z") }
    val Down = Glyph(24f, 1.7f) { line("M5.5 9 l6.5 6.5 L18.5 9") }
    val Onward = Glyph(24f, 1.7f) { line("M9 5.5 l6.5 6.5 L9 18.5") }
    val Minus = Glyph(24f, 1.7f) { line("M5 12 h14") }
    val Done = Glyph(24f, 1.7f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val DoneBold = Glyph(24f, 2.2f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val CrossBold = Glyph(24f, 2.2f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }
    val Up = Glyph(24f, 1.7f) { line("M12 19 V5 M6 11 l6 -6 l6 6") }
    val Again = Glyph(24f, 1.7f) { line("M19 12 a7 7 0 1 1 -2 -5 M19 4 v4 h-4") }
    val Asking = Glyph(24f, 1.7f) { line("M9 9.2 A3 3 0 1 1 13 12 c-0.7 0.4 -1 0.9 -1 1.8 M12 17.5 h0.01") }

    val Microphone = Glyph(24f, 1.7f) {
        box(9f, 3.5f, 6f, 11f, 3f)
        line("M5.5 11.5 a6.5 6.5 0 0 0 13 0 M12 18 v3")
    }

    val Repair = Glyph(24f, 1.7f) {
        line(
            "M14.5 6.5 a4 4 0 0 1 5 -1 l-2.6 2.6 l1.5 1.5 L21 7 a4 4 0 0 1 -5.5 5 L8 19.5 a2 2 0 0 1 -3 -3 " +
                "L12.5 9 a4 4 0 0 1 2 -2.5 z",
        )
    }

    val Offline = Glyph(24f, 1.7f) {
        line(
            "M4 4 l16 16 M8.5 14.5 a5 5 0 0 1 6 -0.6 M5 11 a10 10 0 0 1 3 -2 M19 11 a10 10 0 0 0 -7 -2.8 " +
                "M12 18.5 h0.01",
        )
    }
}
