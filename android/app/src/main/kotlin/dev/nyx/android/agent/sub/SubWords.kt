package dev.nyx.android.agent.sub

import dev.nyx.android.R
import dev.nyx.android.agent.StatusLine
import dev.nyx.android.agent.StatusTone
import dev.nyx.android.agent.joined
import dev.nyx.android.agent.statusLine
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.SubAgent.State
import dev.nyx.android.words.Words

// The words of a subagent. Pure functions.

/** What it is and has done: "Explore · Haiku 5.5 · 3 steps · 45 s". Of one whose pane is [closed], no time runs. */
fun SubAgent.facts(now: Long, words: Words, closed: Boolean = false): String? =
    joined(listOf(type, model, stepCount(words), time(now, words).takeUnless { closed && state == State.Running }), words)

fun SubAgent.stateWord(words: Words): String = words.text(
    when (state) {
        State.Running -> R.string.agent_sub_working
        State.Done -> R.string.agent_sub_done
        State.Failed -> R.string.agent_sub_failed
    },
)

/** At the end of its row: "45 s", "Failed · 8 s", or how it does when nobody knows for how long. */
fun SubAgent.ending(now: Long, words: Words, closed: Boolean): String? = when {
    closed && state == State.Running -> words.text(R.string.agent_closed)
    state == State.Failed -> joined(listOf(stateWord(words), time(now, words)), words)
    else -> time(now, words) ?: stateWord(words)
}

/** What a screen reader says of its state. */
internal fun SubAgent.stateIn(look: TeamLook, words: Words): String =
    if (look.closed && state == State.Running) words.text(R.string.agent_closed) else stateWord(words)

/**
 * Under its name: "Working · 3 steps · 45 s". What the step says goes before the [status] of the conversation. When its
 * pane is [closed], nobody hears any more how it ends.
 */
fun subStatusLine(agent: SubAgent?, status: AgentStatus, now: Long, words: Words, closed: Boolean = false): StatusLine = when {
    status is AgentStatus.ReadOnly -> StatusLine(words.text(R.string.agent_not_connected), StatusTone.Quiet)
    closed && (agent == null || agent.state == State.Running) -> StatusLine(words.text(R.string.agent_closed), StatusTone.Quiet)
    status == AgentStatus.Waiting -> StatusLine(words.text(R.string.agent_waiting), StatusTone.Waiting)
    agent == null && status == AgentStatus.Unavailable -> StatusLine(words.text(R.string.agent_sub_nothing), StatusTone.Quiet)
    agent == null -> statusLine(status, null, words)
    else -> StatusLine(
        joined(listOf(agent.stateWord(words), agent.stepCount(words), agent.time(now, words)), words).orEmpty(),
        when (agent.state) {
            State.Running -> StatusTone.Working
            State.Done -> StatusTone.Finished
            State.Failed -> StatusTone.Stopped
        },
    )
}

private fun SubAgent.stepCount(words: Words): String? = steps?.takeIf { it > 0 }?.let { words.plural(R.plurals.agent_sub_steps, it, it) }

/** How long it works or worked. An end that nobody knows says nothing. */
private fun SubAgent.time(now: Long, words: Words): String? {
    val from = started ?: return null
    val to = ended ?: now.takeIf { state == State.Running } ?: return null
    return lasted((to - from).coerceAtLeast(0), words)
}

/** "45 s", "2 min 5 s", "1 h 5 min". */
internal fun lasted(seconds: Long, words: Words): String {
    val minutes = (seconds / 60).toInt()
    return when {
        minutes < 1 -> words.text(R.string.agent_sub_seconds, seconds.toInt())
        minutes < 60 -> words.text(R.string.agent_sub_minutes, minutes, (seconds % 60).toInt())
        else -> words.text(R.string.time_hours_minutes, minutes / 60, minutes % 60)
    }
}
