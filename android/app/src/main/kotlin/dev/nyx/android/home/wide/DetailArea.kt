package dev.nyx.android.home.wide

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.home.mainPane
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.isEditor
import dev.nyx.android.words.waitingPanes

/**
 * A pane that is shown beside the tabs, in the tab it belongs to. On a large tablet only one of them is [active].
 * [choose] shows another in its place.
 */
data class OpenPane(
    val window: Long,
    val tab: Tab,
    val pane: Pane,
    val active: Boolean = true,
    val choose: (tab: Long, pane: Long) -> Unit = { _, _ -> },
)

/**
 * What other features draw beside the tabs. Each gets the pane it is for.
 *
 * On a foldable [single] fills the area under the name of the tab: the terminal of the one pane that is open. On
 * a large tablet every pane of the tab has a card with its name, and [inSplit] fills the card. [below] is one
 * strip under either: the keys, and on a foldable the panes to switch to. [menu] stands at the end of the bar.
 */
class DetailSlots(
    val single: @Composable (OpenPane) -> Unit = { PaneStateCard(it.pane) },
    val inSplit: @Composable (OpenPane) -> Unit = { PaneStateCard(it.pane) },
    val below: @Composable (OpenPane) -> Unit = {},
    val menu: @Composable (OpenPane) -> Unit = {},
)

/** The ids of the pane the user chose. */
internal data class Chosen(val tab: Long, val pane: Long) {
    companion object {
        val Saver = listSaver<Chosen?, Long>(
            save = { if (it == null) emptyList() else listOf(it.tab, it.pane) },
            restore = { if (it.isEmpty()) null else Chosen(it[0], it[1]) },
        )
    }
}

/**
 * What to show for [chosen], which may have moved to another tab. Before any choice it is what needs the user most. Null
 * when that pane was closed: another one in its place would get the keys that were meant for it.
 */
internal fun Workspace.openPane(chosen: Chosen?): OpenPane? {
    val tabs = windows.flatMap { window -> window.tabs.map { window.id to it } }
    if (chosen != null) {
        val (window, tab) = tabs.find { (_, tab) -> tab.panes.any { it.id == chosen.pane } } ?: return null
        return OpenPane(window, tab, tab.panes.first { it.id == chosen.pane })
    }
    val (window, tab) = waitingPanes().firstOrNull()?.let { it.window to it.tab }
        ?: tabs.firstOrNull { it.second.panes.isNotEmpty() }
        ?: return null
    return OpenPane(window, tab, tab.mainPane() ?: return null)
}

/** The pane to show, if it is there, and what chooses another. It [isEditor] when one runs in it on the Mac just now. */
internal data class Beside(val open: OpenPane?, val choose: (tab: Long, pane: Long) -> Unit, val isEditor: Boolean)

/** Remembers the choice, the first one too. */
@Composable
internal fun rememberOpenPane(workspace: Workspace?): Beside {
    var chosen by rememberSaveable(stateSaver = Chosen.Saver) { mutableStateOf(null) }
    val choose = { tab: Long, pane: Long -> chosen = Chosen(tab, pane) }
    val open = workspace?.openPane(chosen)
    // What is shown stays: another pane must not come under the fingers of the user because its agent began to wait.
    val shown = open?.let { Chosen(it.tab.id, it.pane.id) }
    SideEffect { if (shown != null) chosen = shown }
    return Beside(open?.copy(choose = choose), choose, isEditor = open == null && chosen?.pane?.let { workspace.isEditor(it) } == true)
}

/** Without any there is nothing to open. */
internal val Workspace.hasPanes: Boolean get() = windows.any { window -> window.tabs.any { it.panes.isNotEmpty() } }

/** In the place of a pane that was closed, until the user opens another. */
@Composable
internal fun ClosedPane(bottom: Dp) = EmptyState(
    Glyphs.Prompt,
    stringResource(R.string.home_pane_closed),
    stringResource(R.string.home_pane_closed_text),
    bottom = bottom,
)

/** The name of a tab and its branch, at the start of the bar over its panes. */
@Composable
internal fun TabName(tab: Tab, modifier: Modifier = Modifier) = Column(modifier) {
    Text(
        tab.title,
        Modifier.semantics { heading() },
        style = NyxType.cardTitle,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
    tab.branch?.let { branch ->
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphIcon(Glyphs.Branch, 13.dp, Nyx.colors.muted, description = stringResource(R.string.home_branch))
            Text(
                branch,
                style = NyxType.path,
                color = Nyx.colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
