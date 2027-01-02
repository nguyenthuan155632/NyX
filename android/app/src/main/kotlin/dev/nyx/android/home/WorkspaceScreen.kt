package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.council.CouncilEntries
import dev.nyx.android.council.councilCards
import dev.nyx.android.design.Banner
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.design.WindowShape
import dev.nyx.android.design.windowShape
import dev.nyx.android.home.wide.DetailSlots
import dev.nyx.android.home.wide.LargeHome
import dev.nyx.android.home.wide.LowHome
import dev.nyx.android.home.wide.TwoPaneHome
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Workspace
import dev.nyx.android.look.LookEntry
import dev.nyx.android.look.lookCard
import dev.nyx.android.words.isEmpty

/**
 * The whole workspace of the Mac, arranged for the shape of the window. [workspace] is null until the first
 * snapshot; [now] and [lastSeen], when the link dropped, are in Unix seconds. [mismatch] is set when NyX on the
 * Mac is too old to talk to, [notKnown] when the Mac does not know this phone any more, and [connecting] while the
 * first try since the start is under way. [slots] are what other features draw beside the tabs on a wide screen.
 */
@Composable
fun WorkspaceScreen(
    macName: String,
    online: Boolean,
    workspace: Workspace?,
    now: Long,
    bottom: Dp,
    actions: HomeActions,
    lastSeen: Long? = null,
    mismatch: LinkState.VersionMismatch? = null,
    slots: DetailSlots = DetailSlots(),
    tailscaleOff: Boolean = false,
    notKnown: Boolean = false,
    look: LookEntry? = null,
    connecting: Boolean = false,
    councils: CouncilEntries? = null,
) {
    val home = HomeView(
        macName, online, lastSeen, tailscaleOff, mismatch, workspace, now, bottom, actions,
        onOpen = actions::open,
        onTerminal = actions.openTerminal,
        look = look,
        connecting = connecting,
        councils = councils,
    )
    val shape = windowShape()
    when {
        notKnown -> Column(Modifier.fillMaxSize()) {
            HomeHeader(macName, online = false, actions.openSettings, onUsage = actions.openUsage)
            NotKnown(home)
        }
        workspace == null && home.away -> Column(Modifier.fillMaxSize()) {
            HomeHeader(macName, online = false, actions.openSettings, onUsage = actions.openUsage)
            Unreached(home)
        }
        mismatch != null -> WholeScreen(home) { UpdateNeeded(home, mismatch) }
        workspace != null && workspace.isEmpty -> WholeScreen(home) { NoTabs(home, workspace) }
        shape == WindowShape.Low -> LowHome(home)
        shape == WindowShape.TwoPane -> TwoPaneHome(home, slots)
        shape == WindowShape.Large -> LargeHome(home, slots)
        else -> HomeColumn(home, columns = if (shape == WindowShape.Medium) 2 else 1)
    }
}

/** A state in the place of all tabs, under the header. */
@Composable
private fun WholeScreen(home: HomeView, content: @Composable () -> Unit) = Column(Modifier.fillMaxSize()) {
    HomeHeader(home.macName, home.linked, home.actions.openSettings, onUsage = home.actions.openUsage)
    if (home.away) OfflineBanner(home, UnderBar)
    content()
}

@Composable
internal fun OfflineBanner(
    home: HomeView,
    modifier: Modifier = Modifier,
) = if (home.tailscaleOff) {
    Banner(
        stringResource(R.string.home_tailscale_off),
        Glyphs.Offline,
        Tone.Problem,
        modifier,
        stringResource(R.string.pair_open_tailscale),
        home.actions.openTailscale,
    )
} else {
    OfflineBanner(home.lastSeen, home.now, home.actions.retry, modifier)
}

/** The tabs under each other, as on a phone. It is also the left half of a foldable. */
@Composable
internal fun HomeColumn(home: HomeView, modifier: Modifier = Modifier, columns: Int = 1) = Column(modifier) {
    val loading = home.workspace == null
    HomeHeader(home.macName, home.online, home.actions.openSettings, home.connecting, home.actions.openUsage)
    if (home.away) OfflineBanner(home, UnderBar)
    LazyColumn(
        Modifier.fillMaxSize().fadedUnless(home.online),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp + home.bottom),
        verticalArrangement = Arrangement.spacedBy(if (loading) 14.dp else 12.dp),
    ) {
        if (loading) {
            item(key = "headline") { LoadingHeadline(Modifier.padding(horizontal = 4.dp, vertical = 2.dp)) }
            skeletons()
        } else {
            if (home.online) item(key = "headline") { HomeHeadline(home, Modifier.padding(horizontal = 4.dp, vertical = 2.dp)) }
            waitingCards(home)
            councilCards(home.councils)
            lookCard(home.look, home.now, home.online)
            windows(home, columns)
        }
    }
}

@Composable
internal fun LoadingHeadline(modifier: Modifier = Modifier) =
    Text(stringResource(R.string.home_loading), modifier.semantics { heading() }, style = NyxType.headline)
