package dev.nyx.android.home.tabs

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Menu
import dev.nyx.android.design.MenuItem
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.link.Tab

/** What can be done with a tab from its card. */
class TabMenuActions(
    val rename: (Tab) -> Unit,
    /** It makes its name itself again. */
    val resetName: (Tab) -> Unit,
    val close: (Tab) -> Unit,
    /** Something new in its folder. Null while the Mac cannot. */
    val newSession: ((window: Long, tab: Tab) -> Unit)? = null,
)

/** The three dots on the card of a [tab]. They take less room than a finger needs, and reach over the padding of the card. */
@Composable
internal fun TabMenu(window: Long, tab: Tab, actions: TabMenuActions, enabled: Boolean) {
    var open by remember(tab.id) { mutableStateOf(false) }
    Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
        RoundButton(
            Glyphs.More,
            stringResource(R.string.tab_menu, tab.title),
            { open = true },
            Modifier.requiredSize(Space.touch),
            icon = 20.dp,
            color = Nyx.colors.muted,
            enabled = enabled,
        )
        Menu(
            open,
            { open = false },
            listOfNotNull(
                actions.newSession?.takeIf { tab.folder != null }?.let { start -> MenuItem(stringResource(R.string.tab_new_session), Glyphs.Plus) { start(window, tab) } },
                MenuItem(stringResource(R.string.tab_rename), Glyphs.Pencil) { actions.rename(tab) },
                if (tab.named) MenuItem(stringResource(R.string.tab_reset_name), Glyphs.Undo) { actions.resetName(tab) } else null,
                MenuItem(stringResource(R.string.tab_close), Glyphs.No, grave = true) { actions.close(tab) },
            ),
        )
    }
}
