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
 * What the waiting agents ask, for whoever shows it outside their conversations, and the way to answer it there.
 * A Mac says it with its workspace, in [Pane.ask]. A [sample] does not: this reads along with the conversation of
 * every agent of it while that waits.
 */
class WaitingAsks(
    private val agents: () -> AgentLink,
    sample: Flow<Workspace?>,
    private val scope: CoroutineScope,
) {
    private class Reading(val session: AgentSession, val job: Job)

    private val reading = mutableMapOf<Long, Reading>()
    private val _asks = MutableStateFlow<Map<Long, AgentAsk>>(emptyMap())

    /** Of the sample, by the id of the pane. */
    val asks: StateFlow<Map<Long, AgentAsk>> = _asks.asStateFlow()

    init {
        scope.launch { sample.collect { follow(it.waitingAgents()) } }
    }

    fun answers(pane: Long): AskAnswers = reading[pane]?.session ?: agents().answers(pane)

    private fun follow(waiting: Set<Long>) {
        for (pane in reading.keys - waiting) {
            reading.remove(pane)?.run {
                job.cancel()
                session.close()
            }
            _asks.update { it - pane }
        }
        for (pane in waiting - reading.keys) {
            val session = agents().open(pane)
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
