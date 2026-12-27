package dev.nyx.android.terminal

import dev.nyx.android.R
import dev.nyx.android.link.TermKey
import dev.nyx.android.words.Words

enum class Hold {
    Off,

    /** For the next key only. */
    Next,

    /** Until it is tapped again. */
    Locked,
}

/** What reaches the pane: plain text, or a key with what is held. */
sealed interface Stroke {
    data class Text(val text: String) : Stroke
    data class Press(
        val key: TermKey,
        val ctrl: Boolean = false,
        val alt: Boolean = false,
        val shift: Boolean = false,
    ) : Stroke
}

/** The Ctrl and Alt of the extra keys. One tap holds a key for the next one, a second quick tap locks it. */
data class HeldKeys(val ctrl: Hold = Hold.Off, val alt: Hold = Hold.Off, private val tappedAt: Long = NEVER) {
    val any: Boolean get() = ctrl != Hold.Off || alt != Hold.Off

    fun tapCtrl(now: Long) = copy(ctrl = ctrl.tapped(now), alt = alt, tappedAt = now)

    fun tapAlt(now: Long) = copy(ctrl = ctrl, alt = alt.tapped(now), tappedAt = now)

    private fun Hold.tapped(now: Long) = when (this) {
        Hold.Off -> Hold.Next
        Hold.Next -> if (now - tappedAt <= DOUBLE_TAP_MS) Hold.Locked else Hold.Off
        Hold.Locked -> Hold.Off
    }

    /** After a key: what was held for one key is let go. */
    fun used() = HeldKeys(ctrl.used(), alt.used())

    private fun Hold.used() = if (this == Hold.Next) Hold.Off else this

    fun press(key: TermKey, ctrl: Boolean = false, alt: Boolean = false, shift: Boolean = false) =
        Stroke.Press(key, ctrl || this.ctrl != Hold.Off, alt || this.alt != Hold.Off, shift)

    /** What typing [text] means now, and what is still held afterwards. */
    fun type(text: String): Pair<List<Stroke>, HeldKeys> {
        val strokes = mutableListOf<Stroke>()
        var held = this
        val plain = StringBuilder()
        fun flush() {
            if (plain.isNotEmpty()) strokes += Stroke.Text(plain.toString())
            plain.clear()
        }
        // A line break is Return, and one pair of characters is one line break.
        for (character in text.replace("\r\n", "\n").characters()) {
            val named = when (character) {
                "\n", "\r" -> TermKey.Enter
                "\t" -> TermKey.Tab
                else -> null
            }
            if (named == null && !held.any) {
                plain.append(character)
                continue
            }
            flush()
            // Ctrl knows no capitals, and keyboards like to begin with one.
            val key = named
                ?: TermKey.character(if (held.ctrl != Hold.Off) character.lowercase() else character)
            strokes += held.press(key)
            held = held.used()
        }
        flush()
        return strokes to held
    }

    /** The strip above the keys, or null when nothing is held. */
    fun note(serverRuns: Boolean, words: Words): String? {
        val names = listOfNotNull("Ctrl".takeIf { ctrl != Hold.Off }, "Alt".takeIf { alt != Hold.Off })
        if (names.isEmpty()) return null
        val locked = (ctrl == Hold.Off || ctrl == Hold.Locked) && (alt == Hold.Off || alt == Hold.Locked)
        val text = when {
            names.size > 1 -> if (locked) R.string.terminal_locked_both else R.string.terminal_held_both
            locked -> R.string.terminal_locked_one
            serverRuns && ctrl != Hold.Off -> R.string.terminal_held_server
            else -> R.string.terminal_held_one
        }
        return words.text(text, *names.toTypedArray())
    }

    private companion object {
        const val DOUBLE_TAP_MS = 350L
        const val NEVER = -10_000L
    }
}

/** The code points of a text, each as a text of its own. */
internal fun String.characters(): List<String> = buildList {
    var at = 0
    while (at < length) {
        val next = at + Character.charCount(codePointAt(at))
        add(substring(at, next))
        at = next
    }
}
