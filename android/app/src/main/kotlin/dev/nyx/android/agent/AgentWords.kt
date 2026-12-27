package dev.nyx.android.agent

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Pane
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

// The words of the agent view. Pure functions.

enum class StatusTone { Quiet, Working, Waiting, Finished, Stopped }

/** The line under the name of the agent. */
data class StatusLine(val text: String, val tone: StatusTone)

/** [place] is the title of the tab the agent is in. */
fun statusLine(status: AgentStatus, place: String?): StatusLine = when (status) {
    AgentStatus.Loading -> StatusLine("Opening", StatusTone.Quiet)
    AgentStatus.Ready -> StatusLine(within("Ready", place), StatusTone.Quiet)
    is AgentStatus.Working -> StatusLine(within("Working", place), StatusTone.Working)
    AgentStatus.Waiting -> StatusLine("Waiting for you", StatusTone.Waiting)
    AgentStatus.Finished -> StatusLine("Finished", StatusTone.Finished)
    is AgentStatus.Stopped -> StatusLine("Stopped", StatusTone.Stopped)
    is AgentStatus.ReadOnly -> StatusLine(lastSeen(status.last), StatusTone.Quiet)
    AgentStatus.Unavailable -> StatusLine("Only the terminal can be shown", StatusTone.Quiet)
}

/** The same line over the terminal of the agent in [pane], where only the state of the pane is known. */
fun statusLine(pane: Pane, place: String?, online: Boolean): StatusLine {
    val status = when (pane.state) {
        Pane.State.Waiting -> AgentStatus.Waiting
        Pane.State.Working, Pane.State.Running -> AgentStatus.Working()
        Pane.State.Finished -> AgentStatus.Finished
        Pane.State.Failed -> AgentStatus.Stopped()
        Pane.State.Idle -> AgentStatus.Ready
    }
    return statusLine(if (online) status else AgentStatus.ReadOnly(status), place)
}

private fun within(word: String, place: String?): String = if (place.isNullOrBlank()) word else "$word in $place"

private fun lastSeen(status: AgentStatus?): String = when (status) {
    AgentStatus.Ready -> "Last seen ready"
    is AgentStatus.Working -> "Last seen working"
    AgentStatus.Waiting -> "Last seen waiting for you"
    AgentStatus.Finished -> "Last seen finished"
    is AgentStatus.Stopped -> "Last seen stopped"
    else -> "Not connected"
}

/** What an ask is about, above its question. */
fun askTitle(agent: String, ask: AgentAsk): String = when (ask) {
    is AgentAsk.Choice -> "$agent asks you to choose"
    is AgentAsk.Permission -> "$agent wants to ${deed(ask)}"
}

/** The same while the link is down. [time] is when it began to wait. */
fun missedAskTitle(agent: String, time: String?): String =
    if (time == null) "$agent was waiting" else "$agent was waiting at $time"

fun missedAskNote(ask: AgentAsk): String = when (ask) {
    is AgentAsk.Permission -> "It is still waiting. Nothing was approved."
    is AgentAsk.Choice -> "It is still waiting. Nothing was chosen."
}

private fun deed(ask: AgentAsk.Permission): String = when (ask.tool.lowercase()) {
    "bash", "shell", "exec" -> if (ask.command.orEmpty().startsWith("git push")) "push" else "run a command"
    "edit", "multiedit", "write", "notebookedit", "apply_patch" -> "change a file"
    "read" -> "read a file"
    "webfetch", "websearch" -> "use the web"
    else -> if (ask.tool.isBlank()) "do something" else "use ${ask.tool}"
}

/** What a conversation without a word in it says. */
fun emptyNote(agent: String, folder: String?): String =
    if (folder.isNullOrBlank()) "Tell $agent what to do. It works on your Mac."
    else "Tell $agent what to do. It works in $folder on your Mac."

/** The time of day of [unix] seconds: "14:32", or "2:32 PM" where that is the custom. */
fun clockTime(unix: Long, zone: ZoneId, hours24: Boolean): String =
    DateTimeFormatter.ofPattern(if (hours24) "HH:mm" else "h:mm a", Locale.US)
        .format(Instant.ofEpochSecond(unix).atZone(zone))
