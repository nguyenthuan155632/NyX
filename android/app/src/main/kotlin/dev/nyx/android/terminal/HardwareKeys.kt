package dev.nyx.android.terminal

import android.view.KeyCharacterMap
import android.view.KeyEvent
import dev.nyx.android.link.TermKey

private val Named = mapOf(
    KeyEvent.KEYCODE_ENTER to TermKey.Enter,
    KeyEvent.KEYCODE_NUMPAD_ENTER to TermKey.Enter,
    KeyEvent.KEYCODE_TAB to TermKey.Tab,
    KeyEvent.KEYCODE_ESCAPE to TermKey.Esc,
    KeyEvent.KEYCODE_DEL to TermKey.Backspace,
    KeyEvent.KEYCODE_FORWARD_DEL to TermKey.Delete,
    KeyEvent.KEYCODE_INSERT to TermKey.Insert,
    KeyEvent.KEYCODE_DPAD_UP to TermKey.Up,
    KeyEvent.KEYCODE_DPAD_DOWN to TermKey.Down,
    KeyEvent.KEYCODE_DPAD_LEFT to TermKey.Left,
    KeyEvent.KEYCODE_DPAD_RIGHT to TermKey.Right,
    KeyEvent.KEYCODE_MOVE_HOME to TermKey.Home,
    KeyEvent.KEYCODE_MOVE_END to TermKey.End,
    KeyEvent.KEYCODE_PAGE_UP to TermKey.PageUp,
    KeyEvent.KEYCODE_PAGE_DOWN to TermKey.PageDown,
) + (1..12).associate { KeyEvent.KEYCODE_F1 + it - 1 to TermKey.function(it) }

/**
 * What a key event means to the terminal, or null when it is none of its business, like Back or the volume.
 * [character] gives the character of the key under a set of modifiers.
 */
fun hardwareStroke(keyCode: Int, meta: Int, character: (Int) -> Int): Stroke? {
    val ctrl = meta and KeyEvent.META_CTRL_ON != 0
    val alt = meta and KeyEvent.META_ALT_LEFT_ON != 0
    val shift = meta and KeyEvent.META_SHIFT_ON != 0
    Named[keyCode]?.let { return Stroke.Press(it, ctrl, alt, shift) }

    // The right Alt writes characters on many layouts. Ctrl and the left Alt are for the program in the pane.
    val held = KeyEvent.META_CTRL_MASK or if (alt) KeyEvent.META_ALT_MASK else 0
    val code = character(meta and held.inv())
    if (code == 0 || code and KeyCharacterMap.COMBINING_ACCENT != 0) return null
    val text = String(Character.toChars(code))
    return when {
        ctrl -> Stroke.Press(TermKey.character(text.lowercase()), ctrl = true, alt = alt, shift = shift)
        alt -> Stroke.Press(TermKey.character(text), alt = true)
        else -> Stroke.Text(text)
    }
}
