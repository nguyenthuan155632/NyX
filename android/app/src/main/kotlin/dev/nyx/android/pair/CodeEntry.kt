package dev.nyx.android.pair

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue

/**
 * What stands in the six boxes. The boxes fill from the left without gaps, so this is a short text and a
 * [cursor]: the box the next character goes into. With [overwrite] that character replaces the one in the box.
 */
@Immutable
data class CodeEntry(
    val text: String = "",
    val cursor: Int = text.length,
    val overwrite: Boolean = false,
) {
    val isComplete: Boolean get() = text.length == LENGTH

    /** The highlighted box, or null when all six are filled and none is chosen. */
    val activeBox: Int? get() = cursor.takeIf { it < LENGTH }

    /** The user tapped a box. A box after the first empty one leads to that first empty one. */
    fun choose(box: Int): CodeEntry {
        val at = box.coerceIn(0, text.length)
        return copy(cursor = at, overwrite = at < text.length)
    }

    /**
     * The keyboard turned [text] into [typed], with its cursor at [typedCursor]: a character, a deletion or a
     * paste. Only letters and digits are taken, as upper case. A paste of six or more fills all the boxes.
     */
    fun edit(typed: String, typedCursor: Int): CodeEntry {
        val after = commonEnd(text, typed).coerceAtMost(typed.length - typedCursor.coerceIn(0, typed.length))
        val before = commonStart(text, typed).coerceAtMost(minOf(text.length, typed.length) - after)
        val added = typed.substring(before, typed.length - after)
        val accepted = clean(added)

        if (accepted.length >= LENGTH) return CodeEntry(accepted.take(LENGTH))
        if (added.isNotEmpty() && accepted.isEmpty()) return this

        val whole = (text.take(before) + accepted + text.takeLast(after)).take(LENGTH)
        val at = (before + accepted.length).coerceAtMost(whole.length)
        return CodeEntry(whole, at, overwrite = accepted.isNotEmpty() && at < whole.length)
    }

    /** [pasted] goes in at the cursor, as if typed. */
    fun paste(pasted: String): CodeEntry {
        val end = if (overwrite) cursor + 1 else cursor
        return edit(text.take(cursor) + pasted + text.drop(end), cursor + pasted.length)
    }

    fun toFieldValue() = TextFieldValue(
        text = text,
        selection = if (overwrite) TextRange(cursor, cursor + 1) else TextRange(cursor),
    )

    companion object {
        const val LENGTH = 6

        val Saver = listSaver<CodeEntry, Any>(
            save = { listOf(it.text, it.cursor, it.overwrite) },
            restore = { CodeEntry(it[0] as String, it[1] as Int, it[2] as Boolean) },
        )

        fun clean(raw: String): String = raw.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' }

        private fun commonStart(a: String, b: String): Int = a.commonPrefixWith(b).length

        private fun commonEnd(a: String, b: String): Int = a.commonSuffixWith(b).length
    }
}
