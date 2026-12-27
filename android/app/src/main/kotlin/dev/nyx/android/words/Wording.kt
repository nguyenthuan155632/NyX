package dev.nyx.android.words

import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace

// The words the workspace screen derives from a snapshot. Pure functions: "now" comes in, in Unix seconds.

data class Headline(val title: String, val note: String? = null)

/** An agent that waits for the user, with the tab it is in. */
data class WaitingPane(val window: Long, val tab: Tab, val pane: Pane) {
    val title: String get() = "${pane.name} in ${tab.title}"
    val question: String get() = pane.question?.takeIf { it.isNotBlank() } ?: "It needs an answer from you"
}

/** The one that has waited longest comes first. */
fun Workspace.waitingPanes(): List<WaitingPane> = windows
    .flatMap { window ->
        window.tabs.flatMap { tab ->
            tab.panes.filter { it.state == State.Waiting }.map { WaitingPane(window.id, tab, it) }
        }
    }
    .sortedBy { it.pane.since ?: Long.MAX_VALUE }

fun headline(workspace: Workspace): Headline {
    val waiting = workspace.waitingPanes().size
    if (waiting > 0) return Headline("${countWord(waiting)} ${plural(waiting, "agent is", "agents are")} waiting")

    val panes = workspace.windows.flatMap { it.tabs }.flatMap { it.panes }
    if (panes.isEmpty()) return Headline("No tabs open", "Open a tab in NyX on your Mac and it shows up here.")

    val busy = panes.filter { it.state == State.Working || it.state == State.Running }
    val agents = busy.count { it.kind == Kind.Agent }
    val others = busy.size - agents
    return Headline(
        "All quiet",
        when {
            agents == 1 -> "One agent is working. You’ll hear when it needs you."
            agents > 1 -> "${countWord(agents)} agents are working. You’ll hear when they need you."
            others > 0 -> "No agent is working. ${countWord(others)} ${plural(others, "command is", "commands are")} running."
            else -> "Nothing is running on your Mac."
        },
    )
}

/** What a pane is doing, for the right side of its row. */
fun paneStatus(pane: Pane, now: Long): String {
    val time = pane.since?.let { elapsed(it, now) }
    val detail = pane.detail?.takeIf { it.isNotBlank() }
    return when (pane.state) {
        State.Waiting -> "Needs an answer"
        State.Working -> listOfNotNull("Working", time).joinToString()
        State.Running -> listOfNotNull(
            detail ?: if (pane.kind == Kind.Agent) "Working" else "Running",
            time,
        ).joinToString()
        State.Finished -> listOfNotNull("Finished", detail).joinToString()
        State.Failed -> listOfNotNull("Failed", detail).joinToString()
        State.Idle -> when (pane.kind) {
            Kind.Web, Kind.Editor -> detail ?: "Open"
            else -> "Idle"
        }
    }
}

/** How long ago [since] was: "42 min", "3 h 5 min", "2 days". Null under a minute, which needs no words. */
fun elapsed(since: Long, now: Long): String? {
    val minutes = (now - since) / 60
    val hours = minutes / 60
    val days = hours / 24
    return when {
        minutes < 1 -> null
        hours < 1 -> "$minutes min"
        days < 1 -> if (minutes % 60 == 0L) "$hours h" else "$hours h ${minutes % 60} min"
        else -> "$days ${plural(days.toInt(), "day", "days")}"
    }
}

fun tabCount(count: Int): String = "$count ${plural(count, "tab", "tabs")}"

fun plural(count: Int, one: String, many: String): String = if (count == 1) one else many

private val SmallNumbers = listOf("Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten")

/** A number at the start of a sentence: a word up to ten, digits above. */
fun countWord(count: Int): String = SmallNumbers.getOrNull(count) ?: count.toString()
