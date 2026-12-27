package dev.nyx.android.main

import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
import dev.nyx.android.agent.AgentScreen
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.WideFrom
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.link.Workspace
import dev.nyx.android.notify.FollowNotices
import dev.nyx.android.notify.OpenRequest
import dev.nyx.android.notify.TellOpenPane
import dev.nyx.android.settings.settingsPages
import dev.nyx.android.terminal.TerminalScreen
import dev.nyx.android.words.waitingPanes

/** Everything after pairing. [online] is false while the link is down and the last workspace is still shown. */
@Composable
fun MainScreen(container: AppContainer, macName: String, online: Boolean) {
    val link = container.link
    val nav = rememberNavController()
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val current = nav.currentBackStackEntryAsState().value?.destination

    MainFrame(
        // Null on the terminal, which has the screen for itself.
        selected = Destination.entries.find { current.isAt(it) },
        waiting = workspace?.waitingPanes().orEmpty().size,
        onSelect = nav::select,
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
                    ),
                )
            }
            composable<ChangesRoute> { ChangesScreen(bottom) }
            composable<FindingsRoute> { FindingsScreen(bottom) }
            composable<TerminalRoute> { entry ->
                val route = entry.toRoute<TerminalRoute>()
                TellOpenPane(container.notices, route.pane)
                TerminalScreen(workspace.paneName(route), bottom, onBack = { nav.popBackStack() })
            }
            composable<AgentRoute> { entry ->
                val route = entry.toRoute<AgentRoute>()
                TellOpenPane(container.notices, route.pane)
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
 * The destinations around the [content]: a bar below it, or a rail beside it on a wide screen. Without the bar
 * the content reaches the bottom edge and gets the height of the system bar there, to keep its last line clear.
 */
@Composable
fun MainFrame(
    selected: Destination?,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    content: @Composable (bottom: Dp) -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxSize().background(Nyx.colors.background)) {
        val wide = maxWidth >= WideFrom
        val bar = selected != null && !wide
        val system = WindowInsets.systemBars.union(WindowInsets.displayCutout)
        val bottom = if (bar) 0.dp else system.asPaddingValues().calculateBottomPadding()
        Row(Modifier.windowInsetsPadding(system.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
            if (wide && selected != null) DestinationRail(selected, waiting, onSelect)
            Column(Modifier.weight(1f)) {
                Box(Modifier.weight(1f)) { content(bottom) }
                if (bar) DestinationBar(selected, waiting, onSelect)
            }
        }
    }
}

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

private fun Workspace?.paneName(route: TerminalRoute): String = this?.windows.orEmpty()
    .flatMap { it.tabs }
    .flatMap { it.panes }
    .find { it.id == route.pane }
    ?.name
    ?: "Terminal"
