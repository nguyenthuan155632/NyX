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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusTarget
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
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
class Typing internal constructor(
    /** The screen was turned while the person typed, or after that. The keys that still come are not for the new page either. So it is with a page that begins at rest. */
    private var turned: Boolean = false,
) {
    var inField by mutableStateOf(false)
        internal set

    internal val focus = FocusRequester()

    /** See [restsHere]. */
    internal val rest = FocusRequester()
    internal var rests by mutableStateOf(false)
    internal var hasRest = false

    /** How often a field was taken away, or could no longer be typed into. */
    internal var taken by mutableIntStateOf(0)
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

    /** False when there is no place for it. */
    internal fun toRest(): Boolean {
        rests = true
        return (hasRest && rest.requestFocus()).also { rests = it }
    }

    /** Whether the keys had nowhere to go when the page was last seen. Its window loses the focus after that. */
    internal var atStop = false

    internal suspend fun afterTurn() {
        if (!turned) return
        turned = false
        // The window has a size with its first frame. No focus is given to it before, and with that one Android gives it to Back.
        repeat(2) { withFrameNanos {} }
        if (!inField) toRest()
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
fun rememberTyping(
    /** For what comes over a page: a key pressed before anything in it was tapped does nothing. */
    resting: Boolean = false,
): Typing {
    val typing = rememberSaveable(saver = TypingSaver) { Typing(turned = resting) }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    SideEffect {
        typing.leave = {
            keyboard?.hide()
            // Without a place to rest.
            if (!typing.toRest()) focus.clearFocus()
        }
    }
    LaunchedEffect(typing) { typing.afterTurn() }
    val before = remember { Before() }
    LaunchedEffect(typing.inField, typing.taken) {
        // Taken away while it was typed into. Who leaves it with Tab goes where they like.
        if (before.inField && !typing.inField && typing.taken != before.taken) typing.toRest()
        before.inField = typing.inField
        before.taken = typing.taken
    }
    val up = WindowInsets.isImeVisible
    LaunchedEffect(up) { typing.keyboard(up) }
    LaunchedEffect(up, typing.inField) {
        if (!up || !typing.inField) return@LaunchedEffect
        delay(GOES_MS)
        typing.stayed()
    }
    // Otherwise the system brings the keyboard back together with the app.
    LifecycleStartEffect(typing) {
        typing.atStop = false
        onStopOrDispose {
            typing.putAway()
            typing.atStop = typing.rests
        }
    }
    return typing
}

private val TypingSaver = Saver<Typing, Boolean>(save = { it.inField || it.rests || it.atStop }, restore = { Typing(turned = it) })

/** What was known of the field a moment ago. */
private class Before(var inField: Boolean = false, var taken: Int = 0)

/** Longer than any keyboard takes to go. */
private const val GOES_MS = 1_000L

/** The field that [typing] is about. One that is not [enabled] any more is as good as gone. */
@Composable
fun Modifier.typedInto(typing: Typing, enabled: Boolean = true): Modifier {
    // A field that is taken away while it is typed into does not say that it lost the focus.
    DisposableEffect(typing, enabled) {
        onDispose {
            typing.inField = false
            typing.taken++
        }
    }
    return focusRequester(typing.focus).onFocusChanged { typing.inField = it.isFocused }
}

/**
 * What is around the field that [typing] is about. It has the focus once the field was left, and does nothing with the keys
 * that still come: Android would give them to what is first on the page, and there a space is a tap on Back.
 */
@Composable
fun Modifier.restsHere(typing: Typing): Modifier {
    DisposableEffect(typing) {
        typing.hasRest = true
        onDispose { typing.hasRest = false }
    }
    return focusRequester(typing.rest)
        .onFocusChanged { if (!it.isFocused) typing.rests = false }
        // It would lead to what is first in here, for the next key to press.
        .onKeyEvent { typing.rests && (it.key == Key.Enter || it.key == Key.NumPadEnter) }
        .focusProperties { canFocus = typing.rests }
        .focusTarget()
}

/** A finger that scrolls what is in here puts the keyboard away. */
fun Modifier.dragEnds(typing: Typing) = nestedScroll(typing.drags)
