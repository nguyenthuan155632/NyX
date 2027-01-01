package dev.nyx.android.main

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.toRoute
import dev.nyx.android.agent.NewSessions

/**
 * Leads from the page of an agent, or from the tabs, to the new session that was started there, unless the person went somewhere else meanwhile.
 * The way back from it is to the tabs: the page it came from has nothing to do with what is said there.
 */
@Composable
fun FollowNewSessions(sessions: NewSessions, nav: NavHostController) {
    val entry by nav.currentBackStackEntryAsState()
    // There is none for a moment when the phone was turned.
    LaunchedEffect(entry) { entry?.let { sessions.isAt(it.place) } }
    LaunchedEffect(sessions, nav) {
        sessions.arrivals.collect { at ->
            if (nav.currentBackStackEntry?.place != at.from) return@collect
            nav.navigate(if (at.isAgent) AgentRoute(at.window, at.tab, at.pane) else TerminalRoute(at.window, at.tab, at.pane)) {
                popUpTo(nav.graph.findStartDestination().id)
            }
        }
    }
}

/** As [NewSessions.isAt] has it. */
private val NavBackStackEntry.place: Long?
    get() = when {
        destination.hasRoute<AgentRoute>() -> toRoute<AgentRoute>().pane
        destination.hasRoute<WorkspaceRoute>() -> NewSessions.TABS
        else -> null
    }
