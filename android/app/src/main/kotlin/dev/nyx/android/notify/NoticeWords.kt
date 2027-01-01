package dev.nyx.android.notify

import androidx.annotation.StringRes
import dev.nyx.android.R
import dev.nyx.android.agent.askTitle
import dev.nyx.android.agent.saying
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.LinkState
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
    fun label(words: Words): String

    /** Opens the pane. */
    data class Open(@StringRes val says: Int = R.string.open) : NoticeAction {
        override fun label(words: Words) = words.text(says)
    }

    data object SeeChanges : NoticeAction {
        override fun label(words: Words) = words.text(R.string.notice_see_changes)
    }

    /** Answers the agent. */
    data class Answer(val label: String, val gives: Gives) : NoticeAction {
        override fun label(words: Words) = label
    }

    /** Sends an [answer] that did not arrive once more. */
    data class SendAgain(val answer: Answer) : NoticeAction {
        override fun label(words: Words) = words.text(R.string.notice_send_again)
    }

    /** Lets the user type an answer. */
    data object Reply : NoticeAction {
        override fun label(words: Words) = words.text(R.string.agent_reply)
    }

    data object CheckNow : NoticeAction {
        override fun label(words: Words) = words.text(R.string.notice_check_now)
    }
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

/** The one line of a notification that is not opened: the question, and the command it is about. */
fun NoticeText.line(words: Words): String? {
    val command = command?.trim()?.replace(Blanks, " ")?.takeIf { it.isNotEmpty() } ?: return text
    if (text == null) return command.short()
    return if (command in text) text else words.text(R.string.notice_about, text, command.short())
}

private fun String.short() = if (length <= MOST_IN_LINE) this else take(MOST_IN_LINE - 1).trimEnd() + "…"

private val Blanks = Regex("\\s+")
private const val MOST_IN_LINE = 80

fun Notice.words(choices: NotificationChoices, words: Words): NoticeText = when (says) {
    is Says.Asks -> asking(name, says, choices.answerFromNotification, words)
    is Says.Finished -> NoticeText(
        words.text(R.string.notice_finished, name),
        says.detail,
        listOf(NoticeAction.Open(), NoticeAction.SeeChanges),
    )
    is Says.StoppedWithError -> NoticeText(words.text(R.string.notice_error, name), says.detail, listOf(NoticeAction.Open()))
    is Says.CommandEnded -> NoticeText(
        if (says.failed) words.text(R.string.notice_failed, name) else words.text(R.string.notice_ended, name),
        says.detail,
        listOf(NoticeAction.Open()),
    )
}

private fun asking(name: String, says: Says.Asks, answers: Boolean, words: Words): NoticeText {
    val open = NoticeAction.Open()
    if (says.dialog) {
        val look = NoticeAction.Open(R.string.home_see_terminal)
        return NoticeText(words.text(R.string.notice_needs_you, name), words.text(R.string.dialog_open), listOf(look), remark = says.question)
    }
    val question = says.question ?: words.text(if (says.kept) R.string.kept_question else R.string.home_question_unknown)
    return when (val ask = says.ask) {
        is AgentAsk.Permission -> {
            val title = if (ask.isGrave) askTitle(name, ask, words) else words.text(R.string.notice_needs_answer, name)
            when {
                ask.isGrave -> NoticeText(
                    title,
                    ask.command?.take(MOST_COMMAND) ?: question,
                    listOf(NoticeAction.Open(R.string.notice_open_to_answer)),
                    remark = words.text(if (ask.isCut) R.string.notice_cut else R.string.notice_grave),
                )
                !answers -> NoticeText(title, ask.saying(question, words), listOf(open), ask.command?.take(MOST_COMMAND))
                else -> NoticeText(
                    title,
                    ask.saying(question, words),
                    listOf(
                        NoticeAction.Answer(words.text(R.string.home_approve), Gives.Approval),
                        NoticeAction.Answer(words.text(R.string.home_deny), Gives.Denial),
                        open,
                    ),
                    ask.command?.take(MOST_COMMAND),
                )
            }
        }
        is AgentAsk.Choice -> {
            // Android shows three buttons at most, and one of them opens the app.
            val offered = if (answers) ask.options.take(2) else emptyList()
            NoticeText(
                askTitle(name, ask, words),
                question,
                offered.mapIndexed { index, it -> NoticeAction.Answer(it.shown, Gives.Choice(index)) } + open,
                remark = if (answers) moreAnswers(ask.options.size - offered.size, words) else null,
            )
        }
        null -> NoticeText(
            words.text(R.string.notice_needs_answer, name),
            question,
            if (answers && !says.kept) listOf(NoticeAction.Reply, open) else listOf(open),
        )
    }
}

/** What a notification has room for, many times over. */
private const val MOST_COMMAND = 1_000

private fun moreAnswers(more: Int, words: Words): String? = when {
    more <= 0 -> null
    more == 1 -> words.text(R.string.notice_third_answer)
    else -> words.text(R.string.notice_more_answers, countWord(more, words))
}

/** What a locked phone shows instead: that something happened, not what. */
fun Notice.publicWords(words: Words): NoticeText = when (says) {
    is Says.Asks -> NoticeText(
        words.text(R.string.settings_needs_answer),
        words.text(R.string.notice_public_question),
        listOf(NoticeAction.Open(R.string.notice_unlock)),
    )
    is Says.Finished -> NoticeText(words.text(R.string.notice_public_finished), null, emptyList())
    is Says.StoppedWithError -> NoticeText(words.text(R.string.notice_public_error), null, emptyList())
    is Says.CommandEnded -> NoticeText(words.text(R.string.notice_public_ended), null, emptyList())
}

fun sendingWords(label: String, question: String?, words: Words) =
    NoticeText(words.text(R.string.notice_sending, label), question, emptyList())

/** One that may have arrived is not offered to be sent again: first the person has to look. */
fun failedWords(name: String, question: String?, failed: Phase.Failed, words: Words) = NoticeText(
    words.text(if (failed.unsure) R.string.notice_not_sure else R.string.notice_not_sent),
    when {
        failed.unsure -> words.text(R.string.notice_look_first, name)
        failed.why != null -> failed.why
        question == null -> words.text(R.string.notice_still_waiting, name)
        else -> words.text(R.string.notice_still_waiting_for, name, question)
    },
    if (failed.unsure) listOf(NoticeAction.Open()) else listOf(NoticeAction.SendAgain(failed.answer), NoticeAction.Open()),
    // What was typed is nowhere else.
    remark = (failed.answer.gives as? Gives.Text)?.let { words.text(R.string.notice_your_answer, it.text) },
)

fun offlineWords(name: String, words: Words) = NoticeText(
    words.text(R.string.notice_offline, name),
    words.text(R.string.notice_offline_text),
    listOf(NoticeAction.CheckNow, NoticeAction.Open()),
)

/** What the notice of the open link says. Without the name of the [mac] it is what a locked phone may tell. */
fun LinkState.connectionLine(mac: String?, words: Words): String {
    val (alone, named) = when (this) {
        is LinkState.Reconnecting -> R.string.notice_reconnecting to R.string.notice_reconnecting_to
        is LinkState.VersionMismatch, is LinkState.NotKnown -> R.string.agent_not_connected to R.string.notice_not_connected_to
        else -> R.string.settings_mac_connected to R.string.notice_connected_to
    }
    return if (mac == null) words.text(alone) else words.text(named, mac)
}
