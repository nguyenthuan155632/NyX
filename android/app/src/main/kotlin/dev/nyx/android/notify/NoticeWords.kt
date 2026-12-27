package dev.nyx.android.notify

import dev.nyx.android.agent.askTitle
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.words.Words
import dev.nyx.android.words.countWord

/** What an answer says to the agent. */
sealed interface Gives {
    data object Approval : Gives
    data object Denial : Gives

    /** The option at [index], from 0. */
    data class Choice(val index: Int) : Gives

    /** A typed line, for a question that is known by its words only. */
    data class Text(val text: String) : Gives
}

/** A button of a notice. */
sealed interface NoticeAction {
    val label: String

    /** Opens the pane. */
    data class Open(override val label: String = "Open") : NoticeAction
    data object SeeChanges : NoticeAction { override val label = "See changes" }

    /** Answers the agent. */
    data class Answer(override val label: String, val gives: Gives) : NoticeAction

    /** Sends an [answer] that did not arrive once more. */
    data class SendAgain(val answer: Answer) : NoticeAction { override val label = "Send again" }

    /** Lets the user type an answer. */
    data object Reply : NoticeAction { override val label = "Reply" }
    data object CheckNow : NoticeAction { override val label = "Check now" }
}

/** What stands on a notice. */
data class NoticeText(
    val title: String,
    val text: String?,
    val actions: List<NoticeAction>,
    /** A command, set in the font of a terminal. */
    val command: String? = null,
    /** A line of its own, below the rest. */
    val remark: String? = null,
)

fun Notice.words(choices: NotificationChoices, words: Words): NoticeText = when (says) {
    is Says.Asks -> asking(name, says, choices.answerFromNotification, words)
    is Says.Finished -> NoticeText(
        "$name finished",
        says.detail,
        listOf(NoticeAction.Open(), NoticeAction.SeeChanges),
    )
    is Says.StoppedWithError -> NoticeText("$name stopped with an error", says.detail, listOf(NoticeAction.Open()))
    is Says.CommandEnded -> NoticeText(
        if (says.failed) "$name failed" else "$name ended",
        says.detail,
        listOf(NoticeAction.Open()),
    )
}

private fun asking(name: String, says: Says.Asks, answers: Boolean, words: Words): NoticeText {
    val open = NoticeAction.Open()
    val question = says.question ?: "It needs an answer from you"
    return when (val ask = says.ask) {
        is AgentAsk.Permission -> {
            val title = if (ask.isGrave) askTitle(name, ask, words) else "$name needs an answer"
            when {
                ask.isGrave -> NoticeText(
                    title,
                    ask.command?.take(MOST_COMMAND) ?: question,
                    listOf(NoticeAction.Open("Open to answer")),
                    remark = if (ask.isCut) CUT else "This can’t be undone, so it can’t be approved from here.",
                )
                !answers -> NoticeText(title, question, listOf(open), ask.command)
                else -> NoticeText(
                    title,
                    question,
                    listOf(NoticeAction.Answer("Approve", Gives.Approval), NoticeAction.Answer("Deny", Gives.Denial), open),
                    ask.command,
                )
            }
        }
        is AgentAsk.Choice -> {
            // Android shows three buttons at most, and one of them opens the app.
            val offered = if (answers) ask.options.take(2) else emptyList()
            NoticeText(
                askTitle(name, ask, words),
                question,
                offered.mapIndexed { index, it -> NoticeAction.Answer(it.label, Gives.Choice(index)) } + open,
                remark = if (answers) moreAnswers(ask.options.size - offered.size, words) else null,
            )
        }
        null -> NoticeText(
            "$name needs an answer",
            question,
            if (answers) listOf(NoticeAction.Reply, open) else listOf(open),
        )
    }
}

/** What a notification has room for, many times over. */
private const val MOST_COMMAND = 1_000
private const val CUT = "The command is too long to be shown, so it can’t be approved from here."

private fun moreAnswers(more: Int, words: Words): String? = when {
    more <= 0 -> null
    more == 1 -> "A third answer is in the app."
    else -> "${countWord(more, words)} more answers are in the app."
}

/** What a locked phone shows instead: that something happened, not what. */
fun Notice.publicWords(): NoticeText = when (says) {
    is Says.Asks -> NoticeText(
        "An agent needs an answer",
        "Unlock to see the question",
        listOf(NoticeAction.Open("Unlock and open")),
    )
    is Says.Finished -> NoticeText("An agent finished", null, emptyList())
    is Says.StoppedWithError -> NoticeText("An agent stopped with an error", null, emptyList())
    is Says.CommandEnded -> NoticeText("A command ended", null, emptyList())
}

fun sendingWords(label: String, question: String?) = NoticeText("Sending “$label”", question, emptyList())

fun failedWords(name: String, question: String?, again: NoticeAction.Answer) = NoticeText(
    "Your answer didn’t arrive",
    if (question == null) "$name is still waiting." else "$name is still waiting: $question",
    listOf(NoticeAction.SendAgain(again), NoticeAction.Open()),
)

fun offlineWords(name: String) = NoticeText(
    "Mac offline while $name waits",
    "Open it when your Mac is back. Nothing was approved.",
    listOf(NoticeAction.CheckNow, NoticeAction.Open()),
)
