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
        strokes.forEach(::send)
        return changed
    }

    override fun press(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean) {
        val stroke = held.press(key, ctrl, alt, shift)
        held = held.used()
        send(stroke)
    }

    override fun paste() = onPaste()

    fun extra(action: ExtraKey.Action, onSpeak: () -> Unit) {
        when (action) {
            is ExtraKey.Action.Press -> press(action.key)
            is ExtraKey.Action.Type -> type(action.text)
            ExtraKey.Action.HoldCtrl -> held = held.tapCtrl(SystemClock.uptimeMillis())
            ExtraKey.Action.HoldAlt -> held = held.tapAlt(SystemClock.uptimeMillis())
            ExtraKey.Action.Paste -> paste()
            ExtraKey.Action.Speak -> onSpeak()
        }
    }

    private fun send(stroke: Stroke) {
        when (stroke) {
            is Stroke.Text -> session.type(stroke.text)
            is Stroke.Press -> session.key(stroke.key, stroke.ctrl, stroke.alt, stroke.shift)
        }
        onTyped()
    }
}
