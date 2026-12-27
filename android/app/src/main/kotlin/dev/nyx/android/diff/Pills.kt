package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SegmentedControl

/** One of a few, in a row that scrolls when it is longer than the screen. */
@Composable
fun <T> FilterRow(options: List<Pair<T, String>>, selected: T, modifier: Modifier = Modifier, onSelect: (T) -> Unit) {
    val colors = Nyx.colors
    Row(
        modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for ((value, label) in options) {
            val on = value == selected
            val shape = RoundedCornerShape(16.dp)
            Box(
                Modifier
                    .heightIn(min = 48.dp)
                    .clip(shape)
                    .background(if (on) colors.tint else Color.Transparent)
                    .border(1.dp, if (on) colors.tint else colors.line, shape)
                    .selectable(on, role = Role.Tab) { onSelect(value) }
                    .padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) { Text(label, style = NyxType.label, color = if (on) colors.onTint else colors.muted) }
        }
    }
}

/** Whether long lines wrap or scroll. */
@Composable
fun WrapSwitch(wrap: Boolean, onWrap: (Boolean) -> Unit, modifier: Modifier = Modifier) =
    SegmentedControl(listOf(true, false), wrap, onWrap, modifier, narrow = true) {
        stringResource(if (it) R.string.diff_wrap else R.string.diff_scroll)
    }
