package dev.nyx.android.design

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.lifecycle.compose.LifecycleStartEffect
import kotlinx.coroutines.delay

/**
 * Whether the person types into a field from which something is sent. The field is left whenever the keyboard goes,
 * so that nothing but a tap in the field brings the keyboard back.
 */
@Stable
class Typing {
    var inField by mutableStateOf(false)
        internal set

    internal val focus = FocusRequester()
    internal var leave: () -> Unit = {}
    private var keyboardWasUp = false

    /** The keyboard was put away from here and has yet to go. By then the person can be in the field again. */
    private var goes = false

    /** What was typed is on its way, or the person turns to something else. */
    fun putAway() {
        if (!inField) return
        goes = keyboardWasUp
        leave()
    }

    /** Brings the keyboard, as a tap in the field does. */
    fun begin() {
        focus.requestFocus()
    }

    /** The keyboard came, or went without this page having asked for it, as with Back. */
    internal fun keyboard(up: Boolean) {
        val went = keyboardWasUp && !up
        keyboardWasUp = up
        if (went && !goes) putAway()
        if (went) goes = false
    }

    /** The keyboard is still up so long after the field was tapped again: it came back before it was gone. */
    internal fun stayed() {
        goes = false
    }

    internal val drags = object : NestedScrollConnection {
        override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
            if (source == NestedScrollSource.UserInput && available.y != 0f) putAway()
            return Offset.Zero
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun rememberTyping(): Typing {
    val typing = remember { Typing() }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    SideEffect {
        typing.leave = {
            keyboard?.hide()
            focus.clearFocus()
        }
    }
    val up = WindowInsets.isImeVisible
    LaunchedEffect(up) { typing.keyboard(up) }
    LaunchedEffect(up, typing.inField) {
        if (!up || !typing.inField) return@LaunchedEffect
        delay(GOES_MS)
        typing.stayed()
    }
    // Otherwise the system brings the keyboard back together with the app.
    LifecycleStartEffect(typing) { onStopOrDispose { typing.putAway() } }
    return typing
}

/** Longer than any keyboard takes to go. */
private const val GOES_MS = 1_000L

/** The field that [typing] is about. */
@Composable
fun Modifier.typedInto(typing: Typing): Modifier {
    // A field that is taken away while it is typed into does not say that it lost the focus.
    DisposableEffect(typing) { onDispose { typing.inField = false } }
    return focusRequester(typing.focus).onFocusChanged { typing.inField = it.isFocused }
}

/** A finger that scrolls what is in here puts the keyboard away. */
fun Modifier.dragEnds(typing: Typing) = nestedScroll(typing.drags)
