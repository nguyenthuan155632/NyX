package dev.nyx.android.main

import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavDestination
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import dev.nyx.android.AppContainer
import dev.nyx.android.R
import dev.nyx.android.agent.AgentScreen
import dev.nyx.android.changes.ChangesModel
import dev.nyx.android.changes.ChangesScreen
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.LowRailWidth
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.RailWidth
import dev.nyx.android.design.WindowShape
import dev.nyx.android.design.windowShape
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.findings.FindingsScreen
import dev.nyx.android.findings.PageActions
import dev.nyx.android.findings.findingsLeft
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.home.wide.DetailSlots
import dev.nyx.android.home.wide.OpenPane
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.notify.FollowNotices
import dev.nyx.android.notify.OpenRequest
import dev.nyx.android.notify.TellOpenPane
import dev.nyx.android.pair.openTailscale
import dev.nyx.android.settings.settingsPages
import dev.nyx.android.terminal.TerminalScreen
import dev.nyx.android.words.waitingPanes

/** Everything after pairing. [online] is false while the link is down and the last workspace is still shown. */
@Composable
fun MainScreen(container: AppContainer, macName: String, online: Boolean) {
    val link = container.link
    val nav = rememberNavController()
    val state by link.state.collectAsStateWithLifecycle()
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val current = nav.currentBackStackEntryAsState().value?.destination

    // Only the samples have more than the tabs for now.
    val sample by link.sample.collectAsStateWithLifecycle()
    val sampling = sample != null
    val context = LocalContext.current
    val reviews by container.findings.reviews.collectAsStateWithLifecycle()
    // The destinations whose page has the screen for itself just now.
    val filled = remember { mutableStateMapOf<Destination, Boolean>() }
    fun actions(destination: Destination) = PageActions(
        retry = link::retry,
        leave = { nav.select(Destination.Workspace) },
        fillScreen = { filled[destination] = it },
    )

    MainFrame(
        // Null on the terminal, which has the screen for itself.
        selected = Destination.entries.find { current.isAt(it) && filled[it] != true },
        waiting = workspace?.waitingPanes().orEmpty().size,
        onSelect = nav::select,
        findings = if (sampling) findingsLeft(reviews.valueOrNull().orEmpty()) else 0,
    ) { bottom ->
        NavHost(
            nav,
            startDestination = WorkspaceRoute,
            enterTransition = { fadeIn(tween(180)) },
            exitTransition = { fadeOut(tween(120)) },
        ) {
            composable<WorkspaceRoute> {
                WorkspaceScreen(
                    macName = macName,
                    online = online,
                    workspace = workspace,
                    now = currentTime(workspace),
                    bottom = bottom,
                    actions = HomeActions(
                        openTerminal = { window, tab, pane -> nav.navigate(TerminalRoute(window, tab, pane)) },
                        newTab = link::newTab,
                        retry = link::retry,
                        openSettings = { nav.select(Destination.Settings) },
                        openAgent = { window, tab, pane -> nav.navigate(AgentRoute(window, tab, pane)) },
                        pairAgain = link::pairAgain,
                        openTailscale = context::openTailscale,
                    ),
                    lastSeen = (state as? LinkState.Reconnecting)?.lastSeen,
                    mismatch = state as? LinkState.VersionMismatch,
                    tailscaleOff = (state as? LinkState.Reconnecting)?.tailscaleOff == true,
                    notKnown = state is LinkState.NotKnown,
                    slots = DetailSlots(
                        single = { TerminalPlace(bottom) },
                        menu = { ToConversation(it, nav) },
                    ),
                )
            }
            composable<ChangesRoute> {
                if (!sampling) return@composable NotYet(Glyphs.Changes, R.string.main_changes_not_yet, bottom)
                val changes = viewModel { ChangesModel(container.git) }
                val found = viewModel { FindingsModel(container.findings) }
                val now = currentTime(reviews)
                ChangesScreen(changes, found, container.wraps, now, online, bottom, actions(Destination.Changes))
            }
            composable<FindingsRoute> {
                if (!sampling) return@composable NotYet(Glyphs.Findings, R.string.main_findings_not_yet, bottom)
                val found = viewModel { FindingsModel(container.findings) }
                FindingsScreen(found, currentTime(reviews), online, bottom, actions(Destination.Findings))
            }
            composable<TerminalRoute> { entry ->
                val route = entry.toRoute<TerminalRoute>()
                TellOpenPane(container.notices, route.pane)
                TerminalScreen(
                    window = route.window,
                    tab = route.tab,
                    pane = route.pane,
                    link = link,
                    terminals = container.terminals,
                    store = container.terminalSettings,
                    onBack = { nav.popBackStack() },
                )
            }
            composable<AgentRoute> { entry ->
                val route = entry.toRoute<AgentRoute>()
                TellOpenPane(container.notices, route.pane)
                if (!sampling) {
                    return@composable PlainAgentScreen(
                        workspace.pane(route.pane),
                        online,
                        bottom,
                        onBack = { nav.popBackStack() },
                        onAnswer = { link.answer(route.pane, it) },
                    )
                }
                AgentScreen(
                    agents = container.agents,
                    voice = container.replyVoice,
                    workspace = workspace,
                    pane = route.pane,
                    bottom = bottom,
                    onBack = { nav.popBackStack() },
                    onTerminal = { nav.otherSide(TerminalRoute(route.window, route.tab, route.pane)) },
                    onRetry = link::retry,
                )
            }
            settingsPages(nav, container, macName, bottom)
        }
        // After the graph is set: a notification can lead here before the first frame.
        FollowNotices(container.notices) { request ->
            when (request) {
                is OpenRequest.Agent -> nav.navigate(AgentRoute(request.window, request.tab, request.pane)) {
                    launchSingleTop = true
                }
                is OpenRequest.Terminal -> nav.navigate(TerminalRoute(request.window, request.tab, request.pane)) {
                    launchSingleTop = true
                }
                is OpenRequest.Changes -> nav.select(Destination.Changes)
            }
        }
    }
}

/**
 * The destinations around the [content]: a bar below it, or a rail beside it when the window is wide. Without the bar
 * the content reaches the bottom edge and gets the height of the system bar there, to keep its last line clear.
 */
@Composable
fun MainFrame(
    selected: Destination?,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    findings: Int = 0,
    content: @Composable (bottom: Dp) -> Unit,
) {
    Box(Modifier.fillMaxSize().background(Nyx.colors.background)) {
        val shape = windowShape()
        val bar = selected != null && !shape.hasRail
        val system = WindowInsets.systemBars.union(WindowInsets.displayCutout)
        val bottom = if (bar) 0.dp else system.asPaddingValues().calculateBottomPadding()
        Row(Modifier.windowInsetsPadding(system.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
            if (shape.hasRail && selected != null) {
                val width = if (shape == WindowShape.Low) LowRailWidth else RailWidth
                DestinationRail(selected, waiting, onSelect, findings, width)
            }
            Column(Modifier.weight(1f)) {
                Box(Modifier.weight(1f)) { content(bottom) }
                if (bar) DestinationBar(selected, waiting, onSelect, findings)
            }
        }
    }
}

/** Beside the tabs stands the terminal of an agent. This leads to its conversation. */
@Composable
private fun ToConversation(open: OpenPane, nav: NavHostController) {
    if (open.pane.kind != Pane.Kind.Agent) return
    NyxButton(
        stringResource(R.string.home_conversation),
        { nav.navigate(AgentRoute(open.window, open.tab.id, open.pane.id)) },
        look = ButtonLook.Neutral,
        size = ButtonSize.Small,
    )
}

/** Holds the place of the terminal beside the tabs of a wide screen. */
@Composable
private fun TerminalPlace(bottom: Dp) =
    LaterScreen(Glyphs.Workspace, null, stringResource(R.string.main_terminal_later), bottom)

private fun NavDestination?.isAt(destination: Destination): Boolean =
    this?.hasRoute(destination.route::class) == true

private fun NavHostController.select(destination: Destination) = navigate(destination.route) {
    popUpTo(graph.findStartDestination().id) { saveState = true }
    launchSingleTop = true
    restoreState = true
}

/**
 * From the conversation of an agent to its terminal, or the other way. Going there and back does not pile up:
 * the side that was open before is the one that is shown again.
 */
private inline fun <reified T : Any> NavHostController.otherSide(route: T) {
    val before = previousBackStackEntry
    if (before?.destination?.hasRoute<T>() == true && before.toRoute<T>() == route) popBackStack() else navigate(route)
}

private fun Workspace?.pane(id: Long): Pane? = this?.windows.orEmpty()
    .flatMap { it.tabs }
    .flatMap { it.panes }
    .find { it.id == id }
