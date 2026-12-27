package dev.nyx.android.terminal

/** What is drawn for a character: a text the face with this number can draw. */
data class Drawn(val text: String, val face: Int)

/**
 * Finds a font for every character, so that no cell shows an empty box. [has] says whether a face, of [faces] in
 * the order they are to be tried, can draw a text. [signs] is the face with the most signs.
 */
class Fallback(private val faces: Int, private val signs: Int = 0, private val has: (face: Int, text: String) -> Boolean) {
    private val known = HashMap<String, Drawn>()

    fun of(text: String): Drawn = known.getOrPut(text) { find(text) }

    private fun find(text: String): Drawn {
        // How a symbol is to look, as a letter or as a picture, is not a sign of its own.
        val plain = text.filterNot { it == '\uFE0E' || it == '\uFE0F' }
        val sign = plain.singleOrNull()
        val alike = sign?.let(Alike::get)
        // Of the keys of a player a phone has only coloured pictures, which do not belong between letters.
        if (alike != null && sign in PlayerKeys && '\uFE0F' !in text) drawAlike(alike)?.let { return it }
        for (candidate in listOf(text, plain)) {
            if (candidate.isEmpty()) continue
            for (face in 0 until faces) if (has(face, candidate)) return Drawn(candidate, face)
        }
        return alike?.let(::drawAlike) ?: Drawn(NOTHING, 0)
    }

    private fun drawAlike(text: String): Drawn? =
        (listOf(signs) + (0 until faces)).firstOrNull { has(it, text) }?.let { Drawn(text, it) }

    companion object {
        /** Stands for a character that no font has. */
        const val NOTHING = "·"

        private val PlayerKeys = '⏴'..'⏺'

        /** Signs that phones lack, and those that look most like them. */
        private val Alike: Map<Char, String> = mapOf(
            '⏴' to "◀", '⏵' to "▶", '⏶' to "▲", '⏷' to "▼", '⏺' to "●", '⏹' to "■", '⏸' to "‖",
            '⎿' to "└", '⎯' to "—", '✻' to "*", '✽' to "*", '✢' to "+", '✳' to "*", '✶' to "*", '✴' to "*",
            '❯' to ">", '❮' to "<", '➜' to "→", '✔' to "✓", '✘' to "✗", '◉' to "●", '◯' to "○", '⧉' to "□",
            '◐' to "○", '◓' to "○", '◑' to "○", '◒' to "○", '⚒' to "#", '⚑' to "¶", '↯' to "↓",
        )
    }
}
