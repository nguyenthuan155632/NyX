package dev.nyx.android.design

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp

/**
 * On or off. The knob is large when on and small when off, so colour is not the only sign. Where the whole row
 * toggles, leave [onChange] null and make the row toggleable.
 */
@Composable
fun NyxSwitch(
    checked: Boolean,
    onChange: ((Boolean) -> Unit)?,
    modifier: Modifier = Modifier,
    description: String? = null,
    enabled: Boolean = true,
) {
    val colors = Nyx.colors
    val knob by animateDpAsState(if (checked) 24.dp else 16.dp, label = "knob")
    val left by animateDpAsState(if (checked) 24.dp else 8.dp, label = "left")
    val track = when {
        checked && enabled -> colors.accent
        checked -> colors.muted
        else -> colors.sunken
    }
    Box(
        modifier
            .then(
                if (onChange != null) {
                    Modifier.toggleable(checked, enabled = enabled, role = Role.Switch, onValueChange = onChange)
                } else {
                    Modifier
                },
            )
            .semantics { if (description != null) contentDescription = description }
            .padding(vertical = 8.dp)
            .size(52.dp, 32.dp)
            .background(track, CircleShape)
            .border(2.dp, if (checked) Color.Transparent else colors.muted, CircleShape),
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(Modifier.offset { IntOffset(left.roundToPx(), 0) }.size(knob).background(if (checked) colors.onAccent else colors.muted, CircleShape))
    }
}

/** One of a few: two to four short words side by side on a track. */
@Composable
fun <T> SegmentedControl(
    options: List<T>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    label: @Composable (T) -> String,
) {
    val colors = Nyx.colors
    Row(
        modifier.fillMaxWidth().background(colors.sunken, FieldShape).selectableGroup().padding(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for (option in options) {
            val chosen = option == selected
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .clip(KeyShape)
                    .background(if (chosen) colors.card else Color.Transparent)
                    .border(1.dp, if (chosen) colors.line else Color.Transparent, KeyShape)
                    .selectable(chosen, role = Role.RadioButton, onClick = { onSelect(option) })
                    .padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label(option),
                    style = NyxType.buttonSmall,
                    color = if (chosen) colors.ink else colors.muted,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}
