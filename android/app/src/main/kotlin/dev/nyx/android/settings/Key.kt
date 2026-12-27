package dev.nyx.android.settings

import androidx.annotation.StringRes
import dev.nyx.android.R

/**
 * A key of the row above the keyboard. The terminal decides what it sends; this is what it is called and shows.
 *
 * [face] is its name in full, as keyboards print it, [spoken] how it is read aloud and [short] what fits on the key in the row. [Paste] and [Mic] show an icon instead,
 * see `KeyFace`.
 */
enum class Key(val face: String, @StringRes val spoken: Int, val isWord: Boolean = false, val short: String = face) {
    Esc("Esc", R.string.key_esc, isWord = true),
    Tab("Tab", R.string.key_tab, isWord = true),
    Ctrl("Ctrl", R.string.key_ctrl, isWord = true),
    Alt("Alt", R.string.key_alt, isWord = true),
    Up("↑", R.string.key_up),
    Paste("Paste", R.string.key_paste, isWord = true),
    Mic("Speak", R.string.key_mic, isWord = true),
    Pipe("|", R.string.key_pipe),
    Slash("/", R.string.key_slash),
    Tilde("~", R.string.key_tilde),
    Left("←", R.string.key_left),
    Down("↓", R.string.key_down),
    Right("→", R.string.key_right),
    Dash("-", R.string.key_dash),

    CtrlC("Ctrl C", R.string.key_ctrl_c, isWord = true, short = "^C"),
    CtrlD("Ctrl D", R.string.key_ctrl_d, isWord = true, short = "^D"),
    CtrlR("Ctrl R", R.string.key_ctrl_r, isWord = true, short = "^R"),
    ShiftTab("Shift Tab", R.string.key_shift_tab, isWord = true, short = "S-Tab"),
    Home("Home", R.string.key_home, isWord = true),
    End("End", R.string.key_end, isWord = true),
    PageUp("Page up", R.string.key_page_up, isWord = true, short = "PgUp"),
    PageDown("Page down", R.string.key_page_down, isWord = true, short = "PgDn"),
    Backtick("`", R.string.key_backtick),
    Underscore("_", R.string.key_underscore),
    Ampersand("&", R.string.key_ampersand),
    Dollar("$", R.string.key_dollar),
    OpenBrace("{", R.string.key_open_brace),
    CloseBrace("}", R.string.key_close_brace),
    Backslash("\\", R.string.key_backslash),
    Star("*", R.string.key_star),
    Greater(">", R.string.key_greater),
    Enter("↵", R.string.key_enter),
    Delete("Delete", R.string.key_delete, isWord = true, short = "Del"),
    ;

    companion object {
        /** The row a new phone starts with. */
        val Standard = listOf(Esc, Tab, Ctrl, Alt, Up, Paste, Mic, Pipe, Slash, Tilde, Left, Down, Right, Dash)
    }
}
