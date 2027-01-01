package dev.nyx.android.notify

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.dialogSays
import dev.nyx.android.settings.NotificationChoices

// What to notify about. Pure: two snapshots in, the changes to the notifications out.

/** The workspace at one moment, with the details of the questions in it. */
data class Snapshot(val workspace: Workspace?, val asks: Map<Long, AgentAsk> = emptyMap())

/** One pane that has something to say. There is never more than one notice for a pane. */
data class Notice(
    val window: Long,
    val tab: Long,
    val pane: Long,
    /** The title of the tab, such as "api-server". */
    val place: String,
    /** The name of the pane, such as "claude". */
    val name: String,
    val says: Says,
    /** Unix seconds. */
    val since: Long?,
    /** The pane runs an agent, so it opens as a conversation. */
    val isAgent: Boolean = true,
)

sealed interface Says {
    /**
     * [ask] is null when only the plain question is known. What is [kept] on the Mac is answered there. A [dialog] is answered
     * in the terminal of the pane, and [question] is then what the Mac says of it, if that is a sentence.
     */
    data class Asks(val question: String?, val ask: AgentAsk? = null, val kept: Boolean = false, val dialog: Boolean = false) : Says
    data class Finished(val detail: String?) : Says
    data class StoppedWithError(val detail: String?) : Says
    data class CommandEnded(val detail: String?, val failed: Boolean) : Says
}

sealed interface NoticeChange {
    val pane: Long

    /** Shows [notice] in place of what was shown for its pane. Without [alert] it changes quietly. */
    data class Raise(val notice: Notice, val alert: Boolean = true) : NoticeChange {
        override val pane get() = notice.pane
    }

    data class Clear(override val pane: Long) : NoticeChange
}

private data class Placed(val window: Long, val tab: Long, val place: String, val pane: Pane) {
    fun notice(says: Says) = Notice(window, tab, pane.id, place, pane.name, says, pane.since, pane.kind == Kind.Agent)
}

private fun Snapshot.panes(): Map<Long, Placed> = workspace?.windows.orEmpty().flatMap { window ->
    window.tabs.flatMap { tab -> tab.panes.map { Placed(window.id, tab.id, tab.title, it) } }
}.associateBy { it.pane.id }

/**
 * What changes when the workspace goes from [before] to [after]. [before] is null for the first snapshot: agents
 * that wait are told then, work that had already finished is not. Nothing is raised for the [openPane], which
 * the user is looking at. When they leave it with its question unanswered, that is told after all, quietly.
 * [wasOpen] is the pane that was open at [before].
 */
fun noticeChanges(
    before: Snapshot?,
    after: Snapshot,
    choices: NotificationChoices,
    openPane: Long?,
    wasOpen: Long? = null,
): List<NoticeChange> {
    val old = before?.panes().orEmpty()
    val new = after.panes()
    val gone = (old.keys - new.keys).map { NoticeChange.Clear(it) }
    return gone + new.values.mapNotNull { now ->
        val was = old[now.pane.id]
        if (now.pane.state == State.Waiting) {
            waitingChange(was?.pane, before, now, after, choices, openPane, wasOpen)
        } else {
            endedChange(was?.pane, now, choices, openPane)
        }
    }
}

private fun waitingChange(
    was: Pane?,
    before: Snapshot?,
    now: Placed,
    after: Snapshot,
    choices: NotificationChoices,
    openPane: Long?,
    wasOpen: Long?,
): NoticeChange? {
    val pane = now.pane
    val says = after.asks(pane)
    val left = pane.id == wasOpen && pane.id != openPane
    // The same words with a later beginning are a new question: the last one was answered in between.
    val stillWaiting = was?.state == State.Waiting && (was.since == pane.since || was.since == null)
    val said = if (stillWaiting) before?.asks(was) else null
    return when {
        said == says -> if (left && choices.needsAnswer) NoticeChange.Raise(now.notice(says), alert = false) else null
        // The ask was answered, or can't be read for a moment, and the pane has yet to say what comes next.
        said?.ask != null && says.ask == null && said.question == says.question -> null
        // What is shown for the pane is out of date, and the new question is not to be shown.
        !choices.needsAnswer || pane.id == openPane -> if (was != null) NoticeChange.Clear(pane.id) else null
        // The same question with its details filled in is no news.
        else -> NoticeChange.Raise(
            now.notice(says),
            // Nor is a dialog of which the Mac has no sentence any more, or what one without a sentence asks once that is known.
            alert = said == null || (said.question != null && said.question != says.question && !said.losesItsSentence(says)) || said.isOtherThan(says),
        )
    }
}

/** Both are dialogs, and nothing is said of the second. */
private fun Says.Asks.losesItsSentence(next: Says.Asks) = dialog && next.dialog && next.question == null

/** Two asks that are both known in detail, and are not the same one. */
private fun Says.Asks.isOtherThan(other: Says.Asks) = ask != null && other.ask != null && ask.id != other.ask.id

private fun endedChange(was: Pane?, now: Placed, choices: NotificationChoices, openPane: Long?): NoticeChange? {
    val pane = now.pane
    if (was == null || was.state == pane.state) return null
    val says = ending(was, pane, choices)
    return when {
        says != null && pane.id != openPane -> NoticeChange.Raise(now.notice(says))
        // The answer was given, or new work has begun. A pane that only falls idle keeps its last word.
        was.state == State.Waiting || pane.state != State.Idle -> NoticeChange.Clear(pane.id)
        else -> null
    }
}

/** What there is to tell about work that ended, when the user wants to hear it. */
private fun ending(was: Pane, now: Pane, choices: NotificationChoices): Says? {
    val detail = now.detail?.takeIf { it.isNotBlank() }
    return when (now.kind) {
        Kind.Agent -> when (now.state) {
            State.Finished -> Says.Finished(detail).takeIf { choices.finishes }
            State.Failed -> Says.StoppedWithError(detail).takeIf { choices.stopsWithError }
            else -> null
        }
        Kind.Command, Kind.Shell -> {
            val ended = now.state == State.Finished || now.state == State.Failed || now.state == State.Idle
            val seconds = now.since?.let { end -> was.since?.let { end - it } } ?: 0
            Says.CommandEnded(detail, failed = now.state == State.Failed).takeIf {
                choices.longCommand && was.state == State.Running && ended &&
                    seconds > NotificationChoices.LongCommandSeconds
            }
        }
        Kind.Web, Kind.Editor -> null
    }
}

/** Details that belong to another question than the pane asks are older or newer than it, and are left out. */
private fun Snapshot.asks(pane: Pane): Says.Asks {
    if (pane.isKept) return Says.Asks(null, kept = true)
    if (pane.hasDialog) return Says.Asks(pane.dialogSays, dialog = true)
    val question = pane.question?.takeIf { it.isNotBlank() }
    val ask = (asks[pane.id] ?: pane.ask)?.takeIf { question == null || it.question == question }
    return Says.Asks(question ?: ask?.question, ask)
}

/** The notice of every agent that waits in this snapshot, to draw them again when something around them changes. */
fun Snapshot.waitingNotices(): List<Notice> =
    panes().values.filter { it.pane.state == State.Waiting }.map { it.notice(asks(it.pane)) }

/** Tells one question of a pane from the next: by the id of the ask, or by its words and its beginning. */
val Notice.questionKey: String
    get() {
        val asks = says as? Says.Asks
        return if (asks?.ask != null) "ask ${asks.ask.id}" else "plain $since\n${asks?.question}"
    }

/** False as soon as something else is asked. Details that are missing on one side make no difference. */
fun Notice.asksTheSameAs(other: Notice): Boolean {
    val mine = says as? Says.Asks ?: return false
    val its = other.says as? Says.Asks ?: return false
    if (pane != other.pane) return false
    if (mine.ask != null && its.ask != null) return mine.ask.id == its.ask.id
    return since == other.since && mine.question == its.question
}

/**
 * The notice an answer may still be sent to: its pane waits, and asks what the user read. An answer from an old
 * notification must never land on a newer question, nor one tap approve what is risky.
 */
fun Snapshot.answerable(pane: Long, questionKey: String): Notice? = waitingNotices().find {
    val asks = it.says as Says.Asks
    it.pane == pane && it.questionKey == questionKey && !asks.dialog && (asks.ask as? AgentAsk.Permission)?.isGrave != true
}
