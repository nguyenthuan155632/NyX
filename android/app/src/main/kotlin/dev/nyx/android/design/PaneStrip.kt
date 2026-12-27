package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Under a terminal: a [SplitPicture] of the tab and a [PaneTab] for each of its panes. */
@Composable
fun PaneStrip(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Column(modifier.background(Nyx.colors.background)) {
        Divider()
        Row(
            Modifier.fillMaxWidth().height(56.dp).selectableGroup().padding(horizontal = 10.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
    }
}

/** One pane in a [PaneStrip]. The room is shared by the length of the names, so give no weight. */
@Composable
fun RowScope.PaneTab(status: Status, name: String, selected: Boolean, onClick: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .weight(name.length + 6f)
            .height(48.dp)
            .clip(KeyShape)
            .selectable(selected, role = Role.Tab, onClick = onClick)
            .padding(vertical = 4.dp)
            .background(if (selected) colors.tint else Color.Transparent, KeyShape)
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StatusIcon(status, 14.dp)
        Text(
            name,
            style = NyxType.small.copy(fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium),
            color = if (selected) colors.onTint else colors.muted,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
