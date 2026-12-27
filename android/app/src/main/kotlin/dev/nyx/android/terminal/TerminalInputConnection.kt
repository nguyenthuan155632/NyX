package dev.nyx.android.terminal

import android.content.Context
import android.text.Editable
import android.text.SpannableStringBuilder
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.InputMethodManager
import dev.nyx.android.link.TermKey

/**
 * The text field a keyboard believes it writes into. It only ever holds the word that is open: everything else
 * is in the pane, where the keyboard cannot reach it.
 */
internal class TerminalInputConnection(
    private val view: View,
    private val composer: Composer,
    private val sink: () -> KeySink,
    private val restart: () -> Unit,
) : BaseInputConnection(view, true) {
    private val field = SpannableStringBuilder()

    override fun getEditable(): Editable = field

    override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
        val edit = composer.compose(text.toString())
        super.setComposingText(text, newCursorPosition)
        send(edit)
        return true
    }

    override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
        val edit = composer.commit(text.toString())
        super.commitText(text, newCursorPosition)
        empty()
        send(edit)
        return true
    }

    override fun finishComposingText(): Boolean {
        composer.finish()
        super.finishComposingText()
        empty()
        return true
    }

    /** There is no earlier text the keyboard could open again. */
    override fun setComposingRegion(start: Int, end: Int) = true

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) = delete(beforeLength, afterLength)

    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int) =
        delete(beforeLength, afterLength)

    private fun delete(before: Int, after: Int): Boolean {
        if (before > 0) send(composer.deleteBefore(before))
        repeat(after) { sink().press(TermKey.Delete) }
        return true
    }

    override fun performEditorAction(actionCode: Int): Boolean {
        finishComposingText()
        sink().press(TermKey.Enter)
        return true
    }

    override fun performContextMenuAction(id: Int): Boolean {
        if (id != android.R.id.paste && id != android.R.id.pasteAsPlainText) return false
        finishComposingText()
        sink().paste()
        return true
    }

    private fun empty() {
        field.clear()
        tellCursor()
    }

    private fun send(edit: TypedEdit) {
        repeat(edit.erase) { sink().press(TermKey.Backspace) }
        // With Ctrl or Alt held it became a key, and the keyboard must not go on with that letter.
        if (edit.text.isNotEmpty() && sink().type(edit.text)) restart()
        tellCursor()
    }

    private fun tellCursor() {
        val end = field.length
        val open = composer.word.isNotEmpty()
        val manager = view.context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        manager?.updateSelection(view, end, end, if (open) 0 else -1, if (open) end else -1)
    }
}
