package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab

@Composable
fun TabCard(
    tab: Tab,
    now: Long,
    onOpen: (pane: Long) -> Unit,
    modifier: Modifier = Modifier,
    /** The button to what can be done with it, at the end of its name. */
    menu: (@Composable () -> Unit)? = null,
) {
    NyxCard(modifier.fillMaxWidth(), onClick = tab.mainPane()?.let { pane -> { onOpen(pane.id) } }) {
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(tab.title, style = NyxType.cardTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                tab.folder?.let { Path(it) }
                tab.branch?.let { branch ->
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        GlyphIcon(Glyphs.Branch, 14.dp, Nyx.colors.muted, description = stringResource(R.string.home_branch))
                        Path(branch)
                    }
                }
            }
            LayoutMiniature(tab.layout, tab.panes)
            menu?.invoke()
        }
        Divider()
        Column(Modifier.layoutTrim(PaneRowEdge)) {
            for (pane in tab.panes) PaneRow(pane, now, onOpen = { onOpen(pane.id) })
        }
    }
}

@Composable
private fun Path(text: String) =
    Text(text, style = NyxType.path, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)

/** Where a tap on the card itself leads: to the pane that needs the user, or to the first. */
internal fun Tab.mainPane(): Pane? = panes.firstOrNull { it.state == Pane.State.Waiting } ?: panes.firstOrNull()
