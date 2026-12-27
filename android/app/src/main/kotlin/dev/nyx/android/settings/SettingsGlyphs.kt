package dev.nyx.android.settings

import dev.nyx.android.design.Glyph

/** The icons only the settings use, from their designs. */
internal object SettingsGlyphs {
    val Chevron = Glyph(24f, 1.7f) { line("M9 5.5 l6.5 6.5 L9 18.5") }
    val Chosen = Glyph(24f, 2.2f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val Moon = Glyph(24f, 1.7f) { line("M19.5 14 A8 8 0 1 1 9.5 4.5 A6.5 6.5 0 0 0 19.5 14 z") }
    val Letters = Glyph(24f, 1.7f) { line("M4 18 L9 6 l5 12 M5.7 14 h6.6 M15.5 18 l2.7 -7 l2.8 7 M16.5 15.5 h3.5") }
    val Prompt = Glyph(24f, 1.7f) { line("M5 7 l5 5 l-5 5 M12.5 18 H19") }
    val Bell = Glyph(24f, 1.7f) { line("M6 16.5 V11 a6 6 0 0 1 12 0 v5.5 l1.5 1.5 h-15 z M10 20.5 h4") }
    val Mic = Glyph(24f, 1.7f) {
        box(9f, 3.5f, 6f, 11f, 3f)
        line("M5.5 11.5 a6.5 6.5 0 0 0 13 0 M12 18 v3")
    }
    val Again = Glyph(24f, 1.7f) { line("M19 12 a7 7 0 1 1 -2 -5 M19 4 v4 h-4") }
    val Paste = Glyph(24f, 1.7f) {
        box(5f, 5f, 14f, 15.5f, 2.5f)
        line("M9 3.5 h6 v3 H9 z")
    }
    val Hint = Glyph(24f, 1.7f) { line("M9 9.2 A3 3 0 1 1 13 12 c-0.7 0.4 -1 0.9 -1 1.8 M12 17.5 h0.01") }
}
