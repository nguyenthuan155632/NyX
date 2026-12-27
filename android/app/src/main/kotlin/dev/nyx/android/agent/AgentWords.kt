package dev.nyx.android.agent

import androidx.annotation.StringRes
import dev.nyx.android.R
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Pane
import dev.nyx.android.words.Words
import dev.nyx.android.words.elapsed

// The words of the agent view. Pure functions.

enum class StatusTone { Quiet, Working, Waiting, Finished, Stopped }

/** The line under the name of the agent. */
data class StatusLine(val text: String, val tone: StatusTone)

/**
 * [place] is the title of the tab the agent is in. While it works, it says for how long, if [since] is known, and how
 * many [agents] of its own work for it.
 */
fun statusLine(status: AgentStatus, place: String?, words: Words, since: Long? = null, now: Long = 0, agents: Int = 0): StatusLine {
    // What waits for the person says only that.
    if (agents <= 0 || (status !is AgentStatus.Working && status != AgentStatus.Finished)) return statusLine(status, place, words, since, now)
    // Its place gives way: there is one line.
    val alone = statusLine(status, null, words, since, now)
    val count = if (status is AgentStatus.Working) R.plurals.agent_subs else R.plurals.agent_subs_still
    return alone.copy(text = words.text(R.string.agent_info_and, alone.text, words.plural(count, agents, agents)))
}

private fun statusLine(status: AgentStatus, place: String?, words: Words, since: Long?, now: Long): StatusLine = when (status) {
    AgentStatus.Loading -> StatusLine(words.text(R.string.agent_opening), StatusTone.Quiet)
    AgentStatus.Ready -> StatusLine(words.within(R.string.agent_ready, R.string.agent_ready_in, place), StatusTone.Quiet)
    is AgentStatus.Working -> {
        val works = words.within(R.string.pane_working, R.string.agent_working_in, place)
        val time = since?.let { elapsed(it, now, words) }
        StatusLine(if (time == null) works else words.text(R.string.agent_working_for, works, time), StatusTone.Working)
    }
    AgentStatus.Waiting -> StatusLine(words.text(R.string.agent_waiting), StatusTone.Waiting)
    AgentStatus.Finished -> StatusLine(words.text(R.string.pane_finished), StatusTone.Finished)
    is AgentStatus.Stopped -> StatusLine(words.text(R.string.agent_stopped), StatusTone.Stopped)
    is AgentStatus.ReadOnly -> StatusLine(lastSeen(status.last, words), StatusTone.Quiet)
    AgentStatus.Unavailable -> StatusLine(words.text(R.string.agent_only_terminal), StatusTone.Quiet)
}

/** The same line over the terminal of the agent in [pane], where only the state of the pane is known. */
fun statusLine(pane: Pane, place: String?, online: Boolean, words: Words): StatusLine {
    val status = when (pane.state) {
        Pane.State.Waiting -> AgentStatus.Waiting
        Pane.State.Working, Pane.State.Running -> AgentStatus.Working()
        Pane.State.Finished -> AgentStatus.Finished
        Pane.State.Failed -> AgentStatus.Stopped()
        Pane.State.Idle -> AgentStatus.Ready
    }
    return statusLine(if (online) status else AgentStatus.ReadOnly(status), place, words)
}

private fun Words.within(@StringRes alone: Int, @StringRes inside: Int, place: String?): String =
    if (place.isNullOrBlank()) text(alone) else text(inside, place)

private fun lastSeen(status: AgentStatus?, words: Words): String = when (status) {
    AgentStatus.Ready -> words.text(R.string.agent_last_ready)
    is AgentStatus.Working -> words.text(R.string.agent_last_working)
    AgentStatus.Waiting -> words.text(R.string.agent_last_waiting)
    AgentStatus.Finished -> words.text(R.string.agent_last_finished)
    is AgentStatus.Stopped -> words.text(R.string.agent_last_stopped)
    else -> words.text(R.string.agent_not_connected)
}

/** Whose question it is: that of a subagent, or of the [agent] itself. */
fun AgentAsk?.asker(agent: String): String = this?.agent?.name?.takeIf { it.isNotBlank() } ?: agent

/** The [question] where only the agent has a name beside it: "Read the cart asks: May I read it?" */
fun AgentAsk?.saying(question: String, words: Words): String =
    this?.agent?.name?.takeIf { it.isNotBlank() }?.let { words.text(R.string.agent_sub_asks, it, question) } ?: question

/** What an ask is about, above its question. */
fun askTitle(agent: String, ask: AgentAsk, words: Words): String = when (ask) {
    is AgentAsk.Choice -> words.text(R.string.agent_asks_choice, ask.asker(agent))
    is AgentAsk.Permission -> wants(ask.asker(agent), ask, words)
}

/** The same while the link is down. [time] is when it began to wait. */
fun missedAskTitle(agent: String, time: String?, words: Words): String =
    if (time == null) words.text(R.string.agent_was_waiting, agent) else words.text(R.string.agent_was_waiting_at, agent, time)

fun missedAskNote(ask: AgentAsk, words: Words): String = when (ask) {
    is AgentAsk.Permission -> words.text(R.string.agent_nothing_approved)
    is AgentAsk.Choice -> words.text(R.string.agent_nothing_chosen)
}

private fun wants(agent: String, ask: AgentAsk.Permission, words: Words): String = when (ask.tool.lowercase()) {
    "bash", "shell", "exec" -> {
        val pushes = ask.command.orEmpty().startsWith("git push")
        words.text(if (pushes) R.string.agent_wants_push else R.string.agent_wants_command, agent)
    }
    "edit", "multiedit", "write", "notebookedit", "apply_patch" -> words.text(R.string.agent_wants_change, agent)
    "read" -> words.text(R.string.agent_wants_read, agent)
    "webfetch", "websearch" -> words.text(R.string.agent_wants_web, agent)
    else ->
        if (ask.tool.isBlank()) words.text(R.string.agent_wants_something, agent)
        else words.text(R.string.agent_wants_tool, agent, ask.tool)
}

/** What a conversation without a word in it says. */
fun emptyNote(agent: String, folder: String?, words: Words): String =
    if (folder.isNullOrBlank()) words.text(R.string.agent_empty_mac, agent)
    else words.text(R.string.agent_empty_folder, agent, folder)
