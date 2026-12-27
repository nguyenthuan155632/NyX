package dev.nyx.android.settings

/**
 * A key of the row above the keyboard. The terminal decides what it sends; this is what it is called and shows.
 *
 * [face] is its name in full and [short] what fits on the key in the row. [Paste] and [Mic] show an icon instead,
 * see `KeyFace`.
 */
enum class Key(val face: String, val spoken: String, val isWord: Boolean = false, val short: String = face) {
    Esc("Esc", "Escape", isWord = true),
    Tab("Tab", "Tab", isWord = true),
    Ctrl("Ctrl", "Control", isWord = true),
    Alt("Alt", "Alt", isWord = true),
    Up("↑", "Up"),
    Paste("Paste", "Paste", isWord = true),
    Mic("Speak", "Speak", isWord = true),
    Pipe("|", "Pipe"),
    Slash("/", "Slash"),
    Tilde("~", "Tilde"),
    Left("←", "Left"),
    Down("↓", "Down"),
    Right("→", "Right"),
    Dash("-", "Dash"),

    CtrlC("Ctrl C", "Control C", isWord = true, short = "^C"),
    CtrlD("Ctrl D", "Control D", isWord = true, short = "^D"),
    CtrlR("Ctrl R", "Control R", isWord = true, short = "^R"),
    ShiftTab("Shift Tab", "Shift Tab", isWord = true, short = "S-Tab"),
    Home("Home", "Home", isWord = true),
    End("End", "End", isWord = true),
    PageUp("Page up", "Page up", isWord = true, short = "PgUp"),
    PageDown("Page down", "Page down", isWord = true, short = "PgDn"),
    Backtick("`", "Backtick"),
    Underscore("_", "Underscore"),
    Ampersand("&", "Ampersand"),
    Dollar("$", "Dollar"),
    OpenBrace("{", "Opening brace"),
    CloseBrace("}", "Closing brace"),
    Backslash("\\", "Backslash"),
    Star("*", "Star"),
    Greater(">", "Greater than"),
    Enter("↵", "Return"),
    Delete("Delete", "Delete", isWord = true, short = "Del"),
    ;

    companion object {
        /** The row a new phone starts with. */
        val Standard = listOf(Esc, Tab, Ctrl, Alt, Up, Paste, Mic, Pipe, Slash, Tilde, Left, Down, Right, Dash)
    }
}
