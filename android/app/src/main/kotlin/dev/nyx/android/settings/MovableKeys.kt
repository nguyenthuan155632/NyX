package dev.nyx.android.settings

import androidx.compose.animation.core.animateIntOffsetAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import dev.nyx.android.R
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyCap
import dev.nyx.android.design.KeyHeight
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

private val KeyGap = 6.dp

/** The key that is being dragged and where the finger is, in the pixels of the row. */
private data class Drag(val key: Key, val finger: Offset)

/** The row as it will look. A held key follows the finger, and the others make room for it at once. */
@Composable
internal fun MovableKeys(keys: List<Key>, onMove: (Key, Int) -> Unit, onTap: (Key) -> Unit) {
    val colors = Nyx.colors
    val haptics = LocalHapticFeedback.current
    val current by rememberUpdatedState(keys)
    val move by rememberUpdatedState(onMove)
    var drag by remember { mutableStateOf<Drag?>(null) }
    val lines = keyLines(keys).size

    BoxWithConstraints(
        Modifier
            .fillMaxWidth()
            .clip(CardShape)
            .background(colors.sunken)
            .border(1.dp, colors.line, CardShape)
            .padding(horizontal = 11.dp, vertical = 9.dp)
            .height(KeyHeight * lines + KeyGap * (lines - 1)),
    ) {
        val density = LocalDensity.current
        val perLine = keysPerLine(keys.size)
        val gap = with(density) { KeyGap.toPx() }
        val cellHeight = with(density) { KeyHeight.toPx() } + gap
        val cellWidth = (constraints.maxWidth + gap) / perLine
        val keyWidth = with(density) { (cellWidth - gap).toDp() }

        Box(
            Modifier.matchParentSize().pointerInput(cellWidth, cellHeight) {
                detectDragGesturesAfterLongPress(
                    onDragStart = { at ->
                        val slot = slotAt(at.x, at.y, cellWidth, cellHeight, current.size)
                        drag = Drag(current[slot], at)
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    },
                    onDragEnd = { drag = null },
                    onDragCancel = { drag = null },
                    onDrag = { change, by ->
                        change.consume()
                        drag?.let { held ->
                            val finger = held.finger + by
                            drag = held.copy(finger = finger)
                            val slot = slotAt(finger.x, finger.y, cellWidth, cellHeight, current.size)
                            if (current.indexOf(held.key) != slot) move(held.key, slot)
                        }
                    },
                )
            },
        ) {
            keys.forEachIndexed { index, item ->
                key(item) {
                    val held = drag?.takeIf { it.key == item }
                    val home = IntOffset(
                        ((index % perLine) * cellWidth).toInt(),
                        ((index / perLine) * cellHeight).toInt(),
                    )
                    val target = held?.let { (it.finger - Offset(cellWidth - gap, cellHeight - gap) / 2f).round() } ?: home
                    val place by animateIntOffsetAsState(target, if (held != null) snap() else spring(), label = "key")
                    val spoken = stringResource(item.spoken)
                    KeyCap(
                        Modifier
                            .offset { place }
                            .zIndex(if (held != null) 1f else 0f)
                            .width(keyWidth)
                            .shadow(if (held != null) 8.dp else 0.dp, KeyShape),
                        Modifier
                            .clickable(role = Role.Button, onClickLabel = stringResource(R.string.settings_key_touch)) { onTap(item) }
                            .semantics { contentDescription = spoken },
                        held = held != null,
                    ) { ink -> KeyFace(item, 14.5.sp, ink, inRow = true) }
                }
            }
        }
    }
}

/** What stands on a key. [inRow] is for the narrow keys of the row: a short name, made smaller where it has to be. */
@Composable
fun KeyFace(key: Key, size: TextUnit, color: Color, inRow: Boolean = false) {
    when (key) {
        Key.Paste -> GlyphIcon(Glyphs.Paste, 20.dp, color)
        Key.Mic -> GlyphIcon(Glyphs.Microphone, 20.dp, color)
        else -> BasicText(
            if (inRow) key.short else key.face,
            Modifier.padding(horizontal = if (inRow) 2.dp else 0.dp),
            style = NyxType.paneName.copy(
                fontSize = size,
                fontWeight = FontWeight.Medium,
                fontFamily = if (key.isWord) NyxType.paneName.fontFamily else NyxType.path.fontFamily,
                color = color,
            ),
            maxLines = 1,
            softWrap = false,
            autoSize = if (inRow) TextAutoSize.StepBased(8.sp, size, 0.5.sp) else null,
        )
    }
}
