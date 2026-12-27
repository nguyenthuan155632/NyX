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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How many keys stand in a row on a phone, and how many when it lies on its side. */
private const val NARROW_ROW = 7
private const val WIDE_ROW = 16

/** The keys a phone keyboard does not have. */
@Composable
fun ExtraKeys(keys: List<ExtraKey>, held: HeldKeys, enabled: Boolean, wide: Boolean, onKey: (ExtraKey) -> Unit) {
    if (keys.isEmpty()) return
    val inRow = if (wide) WIDE_ROW else NARROW_ROW
    Column(
        Modifier
            .fillMaxWidth()
            .background(Nyx.colors.sunken)
            .alpha(if (enabled) 1f else 0.5f)
            .padding(horizontal = if (wide) 12.dp else 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        for (row in keys.chunked(inRow)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (key in row) {
                    val hold = when (key.action) {
                        ExtraKey.Action.HoldCtrl -> held.ctrl
                        ExtraKey.Action.HoldAlt -> held.alt
                        else -> Hold.Off
                    }
                    Key(key, hold, enabled, Modifier.weight(1f)) { onKey(key) }
                }
                // The keys of a row that is not full are as wide as those above them.
                if (keys.size > inRow) repeat(inRow - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

private val KeyShape = RoundedCornerShape(12.dp)

@Composable
private fun Key(key: ExtraKey, hold: Hold, enabled: Boolean, modifier: Modifier, onPress: () -> Unit) {
    val colors = Nyx.colors
    val on = hold != Hold.Off
    val ink = if (on) colors.onAccent else colors.ink
    val repeats = (key.action as? ExtraKey.Action.Press)?.repeats == true
    Box(
        modifier
            .height(46.dp)
            .clip(KeyShape)
            .background(if (on) colors.accent else colors.card)
            .border(1.dp, if (on) colors.accent else colors.line, KeyShape)
            .then(if (repeats) Modifier.repeating(enabled, onPress) else Modifier.clickable(enabled, onClick = onPress))
            .semantics {
                role = Role.Button
                contentDescription = key.spoken
                if (on) stateDescription = if (hold == Hold.Locked) "Locked" else "Held for the next key"
            },
        contentAlignment = Alignment.Center,
    ) {
        if (key.glyph != null) {
            GlyphIcon(key.glyph, 20.dp, ink)
        } else {
            val symbol = key.label.length == 1
            Text(
                key.label,
                style = if (symbol) TerminalType.symbolKey else TerminalType.key,
                color = ink,
                textAlign = TextAlign.Center,
                maxLines = 1,
                softWrap = false,
            )
        }
        if (hold == Hold.Locked) {
            Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 6.dp).lockMark(ink))
        }
    }
}

/** Presses once, and after a moment again and again until it is let go. */
@Composable
private fun Modifier.repeating(enabled: Boolean, onPress: () -> Unit): Modifier {
    if (!enabled) return this
    val press by rememberUpdatedState(onPress)
    val scope = rememberCoroutineScope()
    return pointerInput(Unit) {
        detectTapGestures(
            onPress = {
                press()
                val again = scope.launch {
                    delay(400)
                    while (true) {
                        press()
                        delay(55)
                    }
                }
                tryAwaitRelease()
                again.cancel()
            },
        )
    }.semantics {
        onClick {
            press()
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
