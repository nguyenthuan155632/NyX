package dev.nyx.android.link

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * What the waiting agents ask, for whoever shows it outside their conversations. It reads along with the
 * conversation of every agent while that waits, and answers there.
 */
class WaitingAsks(private val agents: AgentLink, workspace: Flow<Workspace?>, private val scope: CoroutineScope) {
    private class Reading(val session: AgentSession, val job: Job)

    private val reading = mutableMapOf<Long, Reading>()
    private val _asks = MutableStateFlow<Map<Long, AgentAsk>>(emptyMap())

    /** By the id of the pane. A pane that waits without an entry here has only its plain question. */
    val asks: StateFlow<Map<Long, AgentAsk>> = _asks.asStateFlow()

    init {
        scope.launch { workspace.collect { follow(it.waitingAgents()) } }
    }

    /** The conversation the ask of [pane] came from, while the agent waits. */
    fun session(pane: Long): AgentSession? = reading[pane]?.session

    private fun follow(waiting: Set<Long>) {
        for (pane in reading.keys - waiting) {
            reading.remove(pane)?.run {
                job.cancel()
                session.close()
            }
            _asks.update { it - pane }
        }
        for (pane in waiting - reading.keys) {
            val session = agents.open(pane)
            val job = scope.launch {
                session.ask.collect { ask -> _asks.update { if (ask == null) it - pane else it + (pane to ask) } }
            }
            reading[pane] = Reading(session, job)
        }
    }
}

private fun Workspace?.waitingAgents(): Set<Long> = this?.windows.orEmpty()
    .flatMap { it.tabs }
    .flatMap { it.panes }
    .filter { it.kind == Pane.Kind.Agent && it.state == Pane.State.Waiting }
    .map { it.id }
    .toSet()
