package dev.nyx.android.agent

import dev.nyx.android.R
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** A new session is there, for whoever still is on the page of the agent in [from]. It [isAgent] unless none showed up in time. */
data class Arrival(val from: Long, val window: Long, val tab: Long, val pane: Long, val isAgent: Boolean)

/**
 * Starts agents like one that is open, each in a tab of its own, and says when there is something to go to. It goes on while
 * the phone is turned or the page is left, but then nobody is taken anywhere. To be used on the main thread.
 */
class NewSessions(
    private val scope: CoroutineScope,
    private val words: Words,
    private val link: NyxLink,
    private val agents: () -> AgentLink,
    private val say: (String) -> Unit,
) {
    private val _starting = MutableStateFlow<Set<Long>>(emptySet())

    /** The panes of the agents that one like them is being started for. */
    val starting: StateFlow<Set<Long>> = _starting.asStateFlow()

    private val _arrivals = Channel<Arrival>(Channel.CONFLATED)
    val arrivals: Flow<Arrival> = _arrivals.receiveAsFlow()

    /** Those whose page was not left since. */
    private val waitedFor = mutableSetOf<Long>()

    /** One like the agent in [pane]. Nothing is done while the last one for it is on its way: it would be a second tab. */
    fun start(pane: Long) {
        if (pane in _starting.value) return
        _starting.update { it + pane }
        waitedFor += pane
        val run = link.run.value.number
        scope.launch {
            try {
                val new = agents().startLike(pane) ?: return@launch
                val isAgent = withTimeoutOrNull(AGENT_MS) { link.workspace.first { it.pane(new)?.kind == Pane.Kind.Agent } } != null
                // After another start of NyX the number is that of some other pane.
                if (link.run.value.number == run) arrived(pane, new, isAgent)
            } finally {
                _starting.update { it - pane }
                waitedFor -= pane
            }
        }
    }

    /** The page of the agent in [pane] is open now, or that of none. */
    fun isAt(pane: Long?) {
        waitedFor.retainAll { it == pane }
    }

    private fun arrived(from: Long, new: Long, isAgent: Boolean) {
        val at = link.workspace.value.arrival(from, new, isAgent)
        when {
            at != null && from in waitedFor -> _arrivals.trySend(at)
            isAgent -> say(words.text(R.string.new_session_started))
            else -> say(words.text(R.string.new_session_tab_only))
        }
    }

    companion object {
        /** From the tab to the agent in it, whose program takes some seconds to start. */
        const val AGENT_MS = 15_000L
    }
}

private fun Workspace?.arrival(from: Long, new: Long, isAgent: Boolean): Arrival? =
    this?.windows.orEmpty().firstNotNullOfOrNull { window ->
        window.tabs.find { tab -> tab.panes.any { it.id == new } }?.let { Arrival(from, window.id, it.id, new, isAgent) }
    }
