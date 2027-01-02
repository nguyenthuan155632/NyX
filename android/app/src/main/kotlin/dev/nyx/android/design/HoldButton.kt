package dev.nyx.android.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key as pressedKey
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The words of a [HoldButton]. */
class HoldWords(
    /** "Hold to approve" */
    val hold: String,
    /** "Approve", for a screen reader, a switch and a keyboard, with which nobody can hold. */
    val press: String,
    /** "Confirm", for the second press with those. */
    val confirm: String,
)

/**
 * For what binds: it has to be held for [HOLD_MS], and fills meanwhile. A tap only says so. Whoever cannot hold presses
 * twice. It is for the one thing that [what] names: when that changes under the finger nothing comes of it. [why] says
 * under the button why it is not [enabled].
 */
@Composable
fun HoldButton(what: Any?, words: HoldWords, onHeld: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, why: String? = null) =
    // Another button for another thing: nothing that was begun on the one goes on with the other.
    key(what, enabled) { ButtonFor(words, onHeld, modifier, enabled, why) }

@Composable
private fun ButtonFor(words: HoldWords, onHeld: () -> Unit, modifier: Modifier, enabled: Boolean, why: String?) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(ButtonSize.Answer.radius)
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val held by rememberUpdatedState(onHeld)
    val filled = remember { Animatable(0f) }
    var tapped by remember { mutableStateOf(false) }
    var asks by remember { mutableStateOf(false) }
    LaunchedEffect(asks, tapped) {
        if (!asks && !tapped) return@LaunchedEffect
        delay(ASKS_MS)
        asks = false
        tapped = false
    }
    fun press() {
        if (asks) held()
        asks = !asks
    }
    // Read here, as a screen reader is told of a change only when the page is composed with it.
    val isAsking = asks
    Column(modifier, Arrangement.spacedBy(6.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = ButtonSize.Answer.height)
                .clip(shape)
                .background(if (enabled) colors.tint else colors.sunken)
                .drawBehind { drawRect(colors.accent.copy(alpha = 0.55f), size = Size(size.width * filled.value, size.height)) }
                .then(
                    if (!enabled) Modifier else Modifier
                        .pointerInput(Unit) {
                            awaitEachGesture {
                                awaitFirstDown()
                                val filling = scope.launch { filled.animateTo(1f, tween(HOLD_MS.toInt(), easing = LinearEasing)) }
                                val through = try {
                                    withTimeout(HOLD_MS) { tapped = waitForUpOrCancellation() != null }
                                    false
                                } catch (e: PointerEventTimeoutCancellationException) {
                                    true
                                }
                                filling.cancel()
                                scope.launch { filled.snapTo(0f) }
                                if (through) {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    held()
                                    // What the finger does from here is for nobody else.
                                    waitForUpOrCancellation()
                                }
                            }
                        }
                        .onKeyEvent {
                            val isPress = it.pressedKey == Key.Enter || it.pressedKey == Key.NumPadEnter || it.pressedKey == Key.DirectionCenter || it.pressedKey == Key.Spacebar
                            if (isPress && it.type == KeyEventType.KeyUp) press()
                            isPress
                        }
                        .focusable(),
                )
                .clearAndSetSemantics {
                    role = Role.Button
                    contentDescription = if (isAsking) words.confirm else words.press
                    if (isAsking) liveRegion = LiveRegionMode.Assertive
                    if (enabled) onClick { press(); true } else disabled()
                }
                .padding(horizontal = 20.dp, vertical = 8.dp),
            contentAlignment = Alignment.Center,
        ) {
            val color = if (enabled) colors.onTint else colors.muted
            Text(if (isAsking) words.confirm else words.hold, style = NyxType.buttonLarge, color = color, textAlign = TextAlign.Center)
        }
        val note = if (enabled) words.hold.takeIf { tapped } else why
        if (note != null) {
            Text(
                note,
                Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                style = NyxType.small,
                color = colors.muted,
                textAlign = TextAlign.Center,
            )
        }
    }
}

const val HOLD_MS = 600L

/** So long the second press is waited for. */
private const val ASKS_MS = 6_000L
