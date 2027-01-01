package dev.nyx.android.design

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp

/** One line of a [Menu]. [grave] is for what takes something away. */
class MenuItem(val label: String, val glyph: Glyph? = null, val grave: Boolean = false, val enabled: Boolean = true, val onClick: () -> Unit)

/** A few actions beside what they are for. */
@Composable
fun Menu(open: Boolean, onDismiss: () -> Unit, items: List<MenuItem>) {
    val colors = Nyx.colors
    // Over a card of the same colour only the edge tells them apart in the dark, where no shadow is seen.
    DropdownMenu(open, onDismiss, shape = RoundedCornerShape(14.dp), containerColor = colors.card, border = BorderStroke(1.dp, colors.line)) {
        for (item in items) {
            val color = if (!item.enabled) colors.muted else if (item.grave) colors.bad else colors.ink
            DropdownMenuItem(
                { Text(item.label, style = NyxType.status, color = color) },
                { onDismiss(); item.onClick() },
                leadingIcon = item.glyph?.let { { GlyphIcon(it, 20.dp, color) } },
                enabled = item.enabled,
            )
        }
    }
}
