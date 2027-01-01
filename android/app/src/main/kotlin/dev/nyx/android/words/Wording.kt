package dev.nyx.android.words

import dev.nyx.android.R
import dev.nyx.android.agent.saying
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace

// The words the workspace screen derives from a snapshot. Pure functions: "now" comes in, in Unix seconds, and
// so do the words.

data class Headline(val title: String, val note: String? = null)

/** An agent that waits for the user, with the tab it is in. */
data class WaitingPane(val window: Long, val tab: Tab, val pane: Pane) {
    fun title(words: Words): String = words.text(R.string.home_pane_in_tab, pane.name, tab.title)

    fun question(words: Words): String = when {
        pane.isKept -> words.text(R.string.kept_question)
        pane.hasDialog -> words.text(R.string.dialog_open)
        else -> pane.ask.saying(pane.question?.takeIf { it.isNotBlank() } ?: words.text(R.string.home_question_unknown), words)
    }
}

/** The one that has waited longest comes first. */
fun Workspace.waitingPanes(): List<WaitingPane> = windows
    .flatMap { window ->
        window.tabs.flatMap { tab ->
            tab.panes.filter { it.state == State.Waiting }.map { WaitingPane(window.id, tab, it) }
        }
    }
    .sortedBy { it.pane.since ?: Long.MAX_VALUE }

val Workspace.isEmpty: Boolean get() = windows.all { it.tabs.isEmpty() }

fun headline(workspace: Workspace, words: Words): Headline {
    val waiting = workspace.waitingPanes().size
    if (waiting > 0) return Headline(words.plural(R.plurals.home_waiting, waiting, countWord(waiting, words)))
    if (workspace.isEmpty) {
        // Those are left out here, and the person sees them on the Mac.
        if (workspace.editors.isNotEmpty()) return Headline(words.text(R.string.home_only_editors), words.text(R.string.home_only_editors_text))
        return Headline(words.text(R.string.home_empty), words.text(R.string.home_empty_text))
    }

    val busy = workspace.windows.flatMap { it.tabs }.flatMap { it.panes }
        .filter { it.state == State.Working || it.state == State.Running }
    val agents = busy.count { it.kind == Kind.Agent }
    val others = busy.size - agents
    return Headline(
        words.text(R.string.home_quiet),
        when {
            agents > 0 -> words.plural(R.plurals.home_quiet_agents, agents, countWord(agents, words))
            others > 0 -> words.plural(R.plurals.home_quiet_commands, others, countWord(others, words))
            else -> words.text(R.string.home_quiet_nothing)
        },
    )
}

/** What a pane is doing, for the right side of its row. */
fun paneStatus(pane: Pane, now: Long, words: Words): String {
    val time = pane.since?.let { elapsed(it, now, words) }
    val detail = pane.detail?.takeIf { it.isNotBlank() }
    fun with(first: String, second: String?) =
        if (second == null) first else words.text(R.string.pane_status_with, first, second)
    return when (pane.state) {
        State.Waiting -> words.text(if (pane.hasDialog) R.string.pane_dialog else R.string.pane_waiting)
        State.Working -> with(words.text(R.string.pane_working), time)
        State.Running -> with(
            detail ?: words.text(if (pane.kind == Kind.Agent) R.string.pane_working else R.string.pane_running),
            time,
        )
        State.Finished -> with(words.text(R.string.pane_finished), detail)
        State.Failed -> with(words.text(R.string.pane_failed), detail)
        State.Idle -> when (pane.kind) {
            Kind.Web, Kind.Editor -> detail ?: words.text(R.string.pane_open)
            else -> words.text(R.string.pane_idle)
        }
    }
}

/** How long ago [since] was: "42 min", "3 h 5 min", "2 days". Null under a minute, which needs no words. */
fun elapsed(since: Long, now: Long, words: Words): String? {
    val minutes = ((now - since) / 60).toInt()
    val hours = minutes / 60
    val days = hours / 24
    return when {
        minutes < 1 -> null
        hours < 1 -> words.text(R.string.time_minutes, minutes)
        days < 1 && minutes % 60 == 0 -> words.text(R.string.time_hours, hours)
        days < 1 -> words.text(R.string.time_hours_minutes, hours, minutes % 60)
        else -> words.plural(R.plurals.time_days, days, days)
    }
}

fun tabCount(count: Int, words: Words): String = words.plural(R.plurals.home_tabs, count, count)

/** How many tabs of [window] are shown. The Mac has no window without any, so one that seems to be has only editors. */
fun tabsIn(window: Window, words: Words): String =
    if (window.tabs.isEmpty()) words.text(R.string.home_window_editors) else tabCount(window.tabs.size, words)

/** A number at the start of a sentence: a word up to ten, digits above. */
fun countWord(count: Int, words: Words): String = words.list(R.array.numbers).getOrNull(count) ?: count.toString()
