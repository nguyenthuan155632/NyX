package dev.nyx.android.terminal

import dev.nyx.android.design.Glyph
import dev.nyx.android.link.TermKey

/**
 * A key of the rows above the keyboard. The [id] is what is stored, so it never changes. [label] is what the key
 * shows unless it has a [glyph], and [spoken] is its name for a screen reader.
 */
enum class ExtraKey(
    val id: String,
    val label: String,
    val spoken: String,
    val action: Action,
    val glyph: Glyph? = null,
) {
    Esc("esc", "Esc", "Escape", Action.Press(TermKey.Esc)),
    Tab("tab", "Tab", "Tab", Action.Press(TermKey.Tab)),
    Ctrl("ctrl", "Ctrl", "Control", Action.HoldCtrl),
    Alt("alt", "Alt", "Alt", Action.HoldAlt),
    Up("up", "↑", "Up", Action.Press(TermKey.Up, repeats = true)),
    Paste("paste", "Paste", "Paste", Action.Paste, TerminalGlyphs.Paste),
    Speak("speak", "Speak", "Speak", Action.Speak, TerminalGlyphs.Speak),
    Pipe("pipe", "|", "Pipe", Action.Type("|")),
    Slash("slash", "/", "Slash", Action.Type("/")),
    Tilde("tilde", "~", "Tilde", Action.Type("~")),
    Left("left", "←", "Left", Action.Press(TermKey.Left, repeats = true)),
    Down("down", "↓", "Down", Action.Press(TermKey.Down, repeats = true)),
    Right("right", "→", "Right", Action.Press(TermKey.Right, repeats = true)),
    Dash("dash", "-", "Dash", Action.Type("-")),

    // Not in the rows at first.
    Enter("enter", "↵", "Return", Action.Press(TermKey.Enter)),
    Home("home", "Home", "Home", Action.Press(TermKey.Home)),
    End("end", "End", "End", Action.Press(TermKey.End)),
    PageUp("pageUp", "PgUp", "Page up", Action.Press(TermKey.PageUp, repeats = true)),
    PageDown("pageDown", "PgDn", "Page down", Action.Press(TermKey.PageDown, repeats = true)),
    Delete("delete", "Del", "Delete", Action.Press(TermKey.Delete, repeats = true)),
    Underscore("underscore", "_", "Underscore", Action.Type("_")),
    Backslash("backslash", "\\", "Backslash", Action.Type("\\")),
    Backtick("backtick", "`", "Backtick", Action.Type("`")),
    Dollar("dollar", "$", "Dollar", Action.Type("$")),
    Ampersand("ampersand", "&", "Ampersand", Action.Type("&")),
    Star("star", "*", "Star", Action.Type("*")),
    Greater("greater", ">", "Greater than", Action.Type(">")),
    ;

    sealed interface Action {
        /** A named key. One that [repeats] does so for as long as it is held down. */
        data class Press(val key: TermKey, val repeats: Boolean = false) : Action
        data class Type(val text: String) : Action
        data object HoldCtrl : Action
        data object HoldAlt : Action
        data object Paste : Action
        data object Speak : Action
    }

    companion object {
        val Default: List<ExtraKey> = entries.takeWhile { it != Enter }

        /** The keys of a stored list. Ids of another version of the app are left out. */
        fun parse(stored: String): List<ExtraKey> =
            stored.split(",").mapNotNull { id -> entries.find { it.id == id } }.distinct()
    }
}
