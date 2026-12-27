package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.settings.Key
import dev.nyx.android.settings.KeyFace
import dev.nyx.android.settings.KeyRow
import dev.nyx.android.settings.keyLines
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How many keys stand in a row where there is room for them. A phone has the lines of the settings. */
private const val WIDE_ROW = 16

/** The keys a phone keyboard does not have, as the user put them together. */
@Composable
fun ExtraKeys(row: KeyRow, held: HeldKeys, enabled: Boolean, wide: Boolean, onKey: (Key, again: Boolean) -> Unit) {
    val haptics = LocalHapticFeedback.current
    val lines = if (wide) row.keys.chunked(WIDE_ROW) else keyLines(row.keys)
    val inLine = lines.firstOrNull()?.size ?: return
    Column(
        Modifier
            .fillMaxWidth()
            .background(Nyx.colors.sunken)
            .alpha(if (enabled) 1f else 0.5f)
            .padding(horizontal = if (wide) 12.dp else 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        for (line in lines) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (key in line) {
                    val action = key.action
                    val hold = when (action) {
                        KeyAction.HoldCtrl -> held.ctrl
                        KeyAction.HoldAlt -> held.alt
                        else -> Hold.Off
                    }
                    val repeats = (action as? KeyAction.Press)?.repeats == true && (row.repeatArrows || !key.isArrow)
                    ExtraKey(key, hold, enabled, repeats, Modifier.weight(1f)) { again ->
                        if (row.buzz) haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
                        onKey(key, again)
                    }
                }
                // The keys of a line that is not full are as wide as those above them.
                repeat(inLine - line.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

private val Shape = RoundedCornerShape(12.dp)

@Composable
private fun ExtraKey(
    key: Key,
    hold: Hold,
    enabled: Boolean,
    repeats: Boolean,
    modifier: Modifier,
    onPress: (again: Boolean) -> Unit,
) {
    val colors = Nyx.colors
    val on = hold != Hold.Off
    val ink = if (on) colors.onAccent else colors.ink
    Box(
        modifier
            .height(46.dp)
            .clip(Shape)
            .background(if (on) colors.accent else colors.card)
            .border(1.dp, if (on) colors.accent else colors.line, Shape)
            .then(if (repeats) Modifier.repeating(enabled, onPress) else Modifier.clickable(enabled) { onPress(false) })
            .semantics {
                role = Role.Button
                contentDescription = key.spoken
                if (on) stateDescription = if (hold == Hold.Locked) "Locked" else "Held for the next key"
            },
        contentAlignment = Alignment.Center,
    ) {
        KeyFace(key, 14.5.sp, ink, inRow = true)
        if (hold == Hold.Locked) {
            Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 6.dp).lockMark(ink))
        }
    }
}

/** Presses once, and after a moment again and again until it is let go. */
@Composable
private fun Modifier.repeating(enabled: Boolean, onPress: (again: Boolean) -> Unit): Modifier {
    if (!enabled) return this
    val press by rememberUpdatedState(onPress)
    val scope = rememberCoroutineScope()
    return pointerInput(Unit) {
        detectTapGestures(
            onPress = {
                press(false)
                val again = scope.launch {
                    delay(400)
                    while (true) {
                        press(true)
                        delay(55)
                    }
                }
                tryAwaitRelease()
                again.cancel()
            },
        )
    }.semantics {
        onClick {
            press(false)
            true
        }
    }
}

/** Says which key is held, right above the keys. */
@Composable
fun HeldNote(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth().background(Nyx.colors.tint).padding(horizontal = 16.dp, vertical = 8.dp),
        style = TerminalType.heldNote,
        color = Nyx.colors.onTint,
    )
}
