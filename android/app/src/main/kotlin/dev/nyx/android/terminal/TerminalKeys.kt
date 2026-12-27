package dev.nyx.android.terminal

import android.os.SystemClock
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TerminalSession

/** Everything typed into one pane goes through here: the keyboards, the extra keys, and what they hold. */
@Stable
class TerminalKeys(
    private val session: TerminalSession,
    private val onPaste: () -> Unit,
    /** After each key, so that the view can go back to where the typing shows. */
    private val onTyped: () -> Unit,
) : KeySink {
    var held by mutableStateOf(HeldKeys())
        private set

    override fun type(text: String): Boolean {
        val (strokes, after) = held.type(text)
        val changed = held.any
        held = after
        strokes.forEach { send(it) }
        return changed
    }

    override fun press(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) {
        val stroke = held.press(key, ctrl, alt, shift)
        held = held.used()
        send(stroke, again)
    }

    override fun paste() = onPaste()

    private var endWord: () -> Unit = {}

    override fun onEndOfWord(end: () -> Unit) {
        endWord = end
    }

    /** [again] is set while the key is held down. */
    fun extra(action: KeyAction, again: Boolean, onSpeak: () -> Unit) {
        if (action != KeyAction.HoldCtrl && action != KeyAction.HoldAlt) endWord()
        when (action) {
            is KeyAction.Press -> press(action.key, action.ctrl, shift = action.shift, again = again)
            is KeyAction.Type -> type(action.text)
            KeyAction.HoldCtrl -> held = held.tapCtrl(SystemClock.uptimeMillis())
            KeyAction.HoldAlt -> held = held.tapAlt(SystemClock.uptimeMillis())
            KeyAction.Paste -> paste()
            KeyAction.Speak -> onSpeak()
        }
    }

    private fun send(stroke: Stroke, again: Boolean = false) {
        when (stroke) {
            is Stroke.Text -> session.type(stroke.text)
            is Stroke.Press -> session.key(stroke.key, stroke.ctrl, stroke.alt, stroke.shift, again)
        }
        onTyped()
    }
}
