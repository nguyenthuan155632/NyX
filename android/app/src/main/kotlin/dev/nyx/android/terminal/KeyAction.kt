package dev.nyx.android.terminal

import dev.nyx.android.link.TermKey
import dev.nyx.android.settings.Key

/** What a key of the row above the keyboard does. */
sealed interface KeyAction {
    /** A named key, or a character together with Ctrl. One that [repeats] does so for as long as it is held down. */
    data class Press(
        val key: TermKey,
        val ctrl: Boolean = false,
        val shift: Boolean = false,
        val repeats: Boolean = false,
    ) : KeyAction

    data class Type(val text: String) : KeyAction
    data object HoldCtrl : KeyAction
    data object HoldAlt : KeyAction
    data object Paste : KeyAction
    data object Speak : KeyAction
}

val Key.isArrow: Boolean get() = this == Key.Up || this == Key.Down || this == Key.Left || this == Key.Right

val Key.action: KeyAction
    get() = when (this) {
        Key.Esc -> KeyAction.Press(TermKey.Esc)
        Key.Tab -> KeyAction.Press(TermKey.Tab)
        Key.Ctrl -> KeyAction.HoldCtrl
        Key.Alt -> KeyAction.HoldAlt
        Key.Up -> KeyAction.Press(TermKey.Up, repeats = true)
        Key.Down -> KeyAction.Press(TermKey.Down, repeats = true)
        Key.Left -> KeyAction.Press(TermKey.Left, repeats = true)
        Key.Right -> KeyAction.Press(TermKey.Right, repeats = true)
        Key.Paste -> KeyAction.Paste
        Key.Mic -> KeyAction.Speak
        Key.CtrlC -> KeyAction.Press(TermKey.character("c"), ctrl = true)
        Key.CtrlD -> KeyAction.Press(TermKey.character("d"), ctrl = true)
        Key.CtrlR -> KeyAction.Press(TermKey.character("r"), ctrl = true)
        Key.ShiftTab -> KeyAction.Press(TermKey.Tab, shift = true)
        Key.Home -> KeyAction.Press(TermKey.Home)
        Key.End -> KeyAction.Press(TermKey.End)
        Key.PageUp -> KeyAction.Press(TermKey.PageUp, repeats = true)
        Key.PageDown -> KeyAction.Press(TermKey.PageDown, repeats = true)
        Key.Enter -> KeyAction.Press(TermKey.Enter)
        Key.Delete -> KeyAction.Press(TermKey.Delete, repeats = true)
        Key.Pipe, Key.Slash, Key.Tilde, Key.Dash, Key.Backtick, Key.Underscore, Key.Ampersand, Key.Dollar,
        Key.OpenBrace, Key.CloseBrace, Key.Backslash, Key.Star, Key.Greater,
        -> KeyAction.Type(face)
    }
