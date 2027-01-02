package dev.nyx.android.home.wide

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.council.councilCards
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SplitPanes
import dev.nyx.android.home.EditorPane
import dev.nyx.android.home.HomeView
import dev.nyx.android.home.LoadingHeadline
import dev.nyx.android.home.MacStatus
import dev.nyx.android.home.OfflineBanner
import dev.nyx.android.home.UsageButton
import dev.nyx.android.home.fadedUnless
import dev.nyx.android.home.skeletons
import dev.nyx.android.home.waitingCards
import dev.nyx.android.home.windows
import dev.nyx.android.look.lookCard

private val ListWidth = 380.dp

/** A large tablet: the tabs, and all the panes of the open one in the places they have on the Mac. */
@Composable
internal fun LargeHome(home: HomeView, slots: DetailSlots) {
    val (open, choose, isEditor) = rememberOpenPane(home.workspace)
    Row(Modifier.fillMaxSize()) {
        TabColumn(home.choosingWith(choose))
        UprightLine()
        Column(Modifier.weight(1f).fadedUnless(home.online).windowInsetsPadding(WindowInsets.ime.only(WindowInsetsSides.Bottom))) {
            if (open != null) {
                TabBar(open, home, slots)
                CompositionLocalProvider(LocalNow provides home.now) {
                    SplitPanes(
                        open.tab.layout,
                        gap = 8.dp,
                        Modifier.weight(1f).padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                    ) { id ->
                        // The tree may name a pane whose description has not arrived yet.
                        val pane = open.tab.panes.find { it.id == id } ?: return@SplitPanes
                        key(id) {
                            PaneCard(pane, active = id == open.pane.id, onChoose = { choose(open.tab.id, id) }) {
                                slots.inSplit(open.copy(pane = pane, active = id == open.pane.id))
                            }
                        }
                    }
                }
                slots.below(open)
            } else if (isEditor) {
                EditorPane(home.bottom)
            } else if (home.workspace?.hasPanes == true) {
                ClosedPane(home.bottom)
            }
        }
    }
}

@Composable
private fun TabColumn(home: HomeView) = LazyColumn(
    Modifier.width(ListWidth).fillMaxHeight(),
    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 16.dp + home.bottom),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    item(key = "title") {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.main_workspace),
                Modifier.weight(1f).semantics { heading() },
                style = NyxType.title,
            )
            UsageButton(home.actions.openUsage)
            MacStatus(home.macName, home.online, home.actions.openSettings, connecting = home.connecting)
        }
    }
    if (home.away) item(key = "offline") { OfflineBanner(home) }
    if (home.workspace == null) {
        item(key = "loading") { LoadingHeadline() }
        skeletons()
    } else {
        val faded = Modifier.fadedUnless(home.online)
        waitingCards(home, faded)
        councilCards(home.councils, faded)
        lookCard(home.look, home.now, home.online, faded)
        windows(home, modifier = faded)
    }
}

/** The name of the open tab and what can be done with it. */
@Composable
private fun TabBar(open: OpenPane, home: HomeView, slots: DetailSlots) = Row(
    Modifier.fillMaxWidth().heightIn(min = 68.dp).padding(horizontal = 16.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    TabName(open.tab, Modifier.weight(1f))
    home.actions.split?.let { split ->
        NyxButton(
            stringResource(R.string.home_split),
            { split(open.pane.id) },
            look = ButtonLook.Neutral,
            enabled = home.online,
            glyph = Glyphs.Split,
            size = ButtonSize.Small,
        )
    }
    NyxButton(
        home.actions.newLabel,
        { home.actions.openNew(open.window) },
        look = ButtonLook.Neutral,
        enabled = home.online,
        glyph = Glyphs.Plus,
        size = ButtonSize.Small,
    )
    slots.menu(open)
}
