package dev.nyx.android.home

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import dev.nyx.android.R
import dev.nyx.android.council.CouncilEntries
import dev.nyx.android.home.tabs.TabMenuActions
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace
import dev.nyx.android.look.LookEntry
import dev.nyx.android.words.WaitingPane
import dev.nyx.android.words.waitingPanes

/** What can be done on the workspace screen. */
class HomeActions(
    /** On a narrow screen. A wide one shows the pane beside the tabs. */
    val openTerminal: (window: Long, tab: Long, pane: Long) -> Unit,
    val newTab: (window: Long) -> Unit,
    val retry: () -> Unit,
    val openSettings: () -> Unit,
    /** To the conversation of an agent. */
    val openAgent: (window: Long, tab: Long, pane: Long) -> Unit,
    /** Splits a pane. The button stays away while the link has no way to do it. */
    val split: ((pane: Long) -> Unit)? = null,
    /** After the Mac said that it does not know this phone. */
    val pairAgain: () -> Unit = {},
    val openTailscale: () -> Unit = {},
    /** To answer the agent in a pane from here. */
    val answers: ((pane: Long) -> AskAnswers)? = null,
    /** To the pictures of a web page. */
    val openPage: ((pane: Long) -> Unit)? = null,
    /** Asks what is to run in a new tab. Null while the Mac can only open an empty one. */
    val newSession: ((window: Long) -> Unit)? = null,
    /** What can be done with a tab. Null while the Mac has no way to do it. */
    val tabMenu: TabMenuActions? = null,
    /** To how much of their limits the agents have used. Null while the Mac does not tell. */
    val openUsage: (() -> Unit)? = null,
) {
    /** In a new tab: what the person chooses, or a shell where the Mac has no more to offer. */
    fun openNew(window: Long) = if (newSession != null) newSession.invoke(window) else newTab(window)

    /** What the button to [openNew] says. */
    val newLabel: String
        @Composable get() = stringResource(if (newSession == null) R.string.home_new_tab else R.string.new_session)

    /** An agent opens as a conversation, a web page as its picture, everything else as a terminal. */
    fun open(window: Long, tab: Tab, pane: Long) {
        val kind = tab.panes.find { it.id == pane }?.kind
        when {
            kind == Pane.Kind.Agent -> openAgent(window, tab.id, pane)
            kind == Pane.Kind.Web && openPage != null -> openPage.invoke(pane)
            else -> openTerminal(window, tab.id, pane)
        }
    }
}

/** Everything the parts of the workspace screen show, and where their taps lead in the arrangement at hand. */
@Immutable
internal class HomeView(
    val macName: String,
    val online: Boolean,
    val lastSeen: Long?,
    val tailscaleOff: Boolean,
    val mismatch: LinkState.VersionMismatch?,
    val workspace: Workspace?,
    val now: Long,
    val bottom: Dp,
    val actions: HomeActions,
    /** A pane was tapped: it opens on a screen of its own, or in the other half of this one. */
    val onOpen: (window: Long, tab: Tab, pane: Long) -> Unit,
    val onTerminal: (window: Long, tab: Long, pane: Long) -> Unit,
    /** The way to the pictures of the Mac. */
    val look: LookEntry? = null,
    /** The first try since the app was started is under way. */
    val connecting: Boolean = false,
    /** The Councils, when the Mac has any. */
    val councils: CouncilEntries? = null,
) {
    val waiting: List<WaitingPane> = workspace?.waitingPanes().orEmpty()

    /** With another version on the Mac there is still a link to it. */
    val linked: Boolean get() = online || mismatch != null

    /** It was tried, and the Mac does not answer. */
    val away: Boolean get() = !linked && !connecting

    /** The same with the panes shown beside the tabs by [choose]. */
    fun choosingWith(choose: (tab: Long, pane: Long) -> Unit) = HomeView(
        macName, online, lastSeen, tailscaleOff, mismatch, workspace, now, bottom, actions,
        onOpen = { _, tab, pane -> choose(tab.id, pane) },
        onTerminal = { _, tab, pane -> choose(tab, pane) },
        look = look,
        connecting = connecting,
        councils = councils,
    )
}
