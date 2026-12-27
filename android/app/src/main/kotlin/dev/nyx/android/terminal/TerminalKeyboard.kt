package dev.nyx.android.terminal

import android.content.res.Configuration
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyCap
import dev.nyx.android.design.KeyGap
import dev.nyx.android.design.KeyHeight
import dev.nyx.android.design.described

/**
 * The keyboard on the screen, for one terminal. It comes up when it is asked for and at no other time: not with new
 * output, nor when the link or the app comes back. With [starts] it is asked for once, as the terminal is first shown.
 * With [alone] nothing else on the page can be typed into, so an attached keyboard types here from the beginning.
 */
@Stable
class TerminalKeyboard(private var starts: Boolean = false, private val alone: Boolean = false) {
    internal val focus = FocusRequester()
    internal var node: TerminalInputNode? = null

    fun show() {
        val node = this.node ?: return
        focus.requestFocus()
        node.showKeyboard()
    }

    /** The terminal keeps the focus, so an attached keyboard goes on typing. */
    fun hide() {
        node?.hideKeyboard()
    }

    internal fun start(attached: Boolean) {
        if (starts) show() else if (attached && alone) focus.requestFocus()
        starts = false
    }
}

/** Puts the keyboard away while it is [shown], and brings it back. */
@Composable
internal fun KeyboardKey(shown: Boolean, height: Dp, enabled: Boolean, onClick: () -> Unit) = KeyCap(
    Modifier.width(44.dp).height(height),
    Modifier
        .clickable(enabled, role = Role.Button, onClick = onClick)
        .described(stringResource(if (shown) R.string.terminal_hide_keyboard else R.string.terminal_show_keyboard)),
) { ink -> GlyphIcon(if (shown) Glyphs.KeyboardDown else Glyphs.Keyboard, 22.dp, ink) }

/**
 * What stands after the lines of the keys: the one for a picture over [last], or beside it where there is only one line.
 * Without [onPicture] there is only [last].
 */
@Composable
internal fun EndKeys(height: Dp, onPicture: (() -> Unit)?, enabled: Boolean, last: @Composable (height: Dp) -> Unit) = when {
    onPicture == null -> last(height)
    height > KeyHeight -> Column(verticalArrangement = Arrangement.spacedBy(KeyGap)) {
        PictureKey(enabled, onPicture)
        last(height - KeyHeight - KeyGap)
    }
    else -> Row(horizontalArrangement = Arrangement.spacedBy(KeyGap)) {
        PictureKey(enabled, onPicture)
        last(height)
    }
}

@Composable
private fun PictureKey(enabled: Boolean, onClick: () -> Unit) = KeyCap(
    Modifier.width(44.dp).alpha(if (enabled) 1f else 0.5f),
    Modifier.clickable(enabled, role = Role.Button, onClick = onClick).described(stringResource(R.string.attach_send)),
) { ink -> GlyphIcon(Glyphs.Picture, 22.dp, ink) }

/** Whether a keyboard is attached to the phone and not folded away. */
@Composable
internal fun hasAttachedKeyboard(): Boolean = LocalConfiguration.current.run {
    keyboard == Configuration.KEYBOARD_QWERTY && hardKeyboardHidden != Configuration.HARDKEYBOARDHIDDEN_YES
}
