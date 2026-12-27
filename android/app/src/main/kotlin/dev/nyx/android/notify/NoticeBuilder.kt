package dev.nyx.android.notify

import android.app.Notification
import android.content.Context
import android.content.res.Configuration
import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import dev.nyx.android.R
import dev.nyx.android.design.DarkColors
import dev.nyx.android.design.LightColors
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.words.ResourceWords
import dev.nyx.android.words.Words

/** What is happening to a notice, beyond what it says. */
sealed interface Phase {
    data object Plain : Phase
    data class Sending(val label: String) : Phase

    /** [answer] is the one that did not arrive. */
    data class Failed(val answer: NoticeAction.Answer) : Phase

    /** The link is down, so the question cannot be answered. */
    data object Offline : Phase
}

fun Notice.words(phase: Phase, choices: NotificationChoices, words: Words): NoticeText = when (phase) {
    Phase.Plain -> words(choices, words)
    is Phase.Sending -> sendingWords(phase.label, question)
    is Phase.Failed -> failedWords(name, question, phase.answer)
    Phase.Offline -> offlineWords(name)
}

private val Notice.question: String? get() = (says as? Says.Asks)?.question

/** Turns notices into the notifications of Android. */
class NoticeBuilder(private val context: Context) {
    private val words: Words get() = ResourceWords(context.resources)

    /** [hidden] shows no more than a locked phone may tell, whatever the phone is set to. */
    fun build(
        notice: Notice,
        macName: String,
        choices: NotificationChoices,
        phase: Phase = Phase.Plain,
        alert: Boolean = true,
        hidden: Boolean = false,
    ): Notification {
        val public = compose(notice, notice.publicWords())
        val shown = if (hidden) public else compose(notice, notice.words(phase, choices, words)).setSubText(notice.place)
        if (!hidden && phase is Phase.Sending) shown.setProgress(0, 0, true)
        val lockScreen =
            if (choices.questionsOnLockScreen) NotificationCompat.VISIBILITY_PUBLIC else NotificationCompat.VISIBILITY_PRIVATE
        return shown
            .setGroup(group(macName))
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setVisibility(lockScreen)
            .setPublicVersion(compose(notice, notice.publicWords()).build())
            .setOnlyAlertOnce(!alert)
            .setSilent(!notice.hasSound)
            .setAutoCancel(notice.says !is Says.Asks)
            .build()
    }

    private fun compose(notice: Notice, words: NoticeText): NotificationCompat.Builder {
        val builder = base(notice.channel)
            .setColor(if (notice.says is Says.Asks) colors.accent.toArgb() else colors.muted.toArgb())
            .setContentTitle(words.title)
            .setContentText(words.text)
            .setContentIntent(NoticeLinks.open(context, notice.target))
            .setDeleteIntent(NoticeLinks.dismissed(context, notice.pane))
            .setAllowSystemGeneratedContextualActions(false)
            .setCategory(
                when (notice.says) {
                    is Says.Asks -> NotificationCompat.CATEGORY_MESSAGE
                    is Says.StoppedWithError -> NotificationCompat.CATEGORY_ERROR
                    else -> NotificationCompat.CATEGORY_STATUS
                },
            )
        if (words.text != null) builder.setStyle(NotificationCompat.BigTextStyle().bigText(words.whole()))
        if (notice.since != null) builder.setWhen(notice.since * 1000).setShowWhen(true)
        for (action in words.actions) builder.addAction(button(notice, action))
        return builder
    }

    private fun button(notice: Notice, action: NoticeAction): NotificationCompat.Action {
        val intent = when (action) {
            is NoticeAction.Open -> NoticeLinks.open(context, notice.target)
            NoticeAction.SeeChanges -> NoticeLinks.open(context, OpenRequest.Changes(notice.pane))
            is NoticeAction.Answer -> NoticeLinks.answer(context, notice, action)
            is NoticeAction.SendAgain -> NoticeLinks.answer(context, notice, action.answer)
            NoticeAction.Reply -> NoticeLinks.reply(context, notice)
            NoticeAction.CheckNow -> NoticeLinks.checkNow(context)
        }
        val button = NotificationCompat.Action.Builder(0, action.label, intent).setAllowGeneratedReplies(false)
        // An answer makes something happen on the Mac, so a locked phone asks to be unlocked first.
        if (action is NoticeAction.Answer || action is NoticeAction.SendAgain || action is NoticeAction.Reply) {
            button.setAuthenticationRequired(true)
        }
        if (action is NoticeAction.Reply) {
            button.addRemoteInput(RemoteInput.Builder(NoticeLinks.ReplyKey).setLabel("Type an answer").build())
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
        }
        return button.build()
    }

    /** Android folds the notices of one Mac together under this one. It makes no sound itself. */
    fun summary(macName: String, notices: Collection<Notice>): Notification =
        base(if (notices.any { it.says is Says.Asks }) Channels.Answer else Channels.Finished)
            .setColor(colors.accent.toArgb())
            .setContentTitle("NyX")
            .setSubText(macName)
            .setGroup(group(macName))
            .setGroupSummary(true)
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setOnlyAlertOnce(true)
            .setContentIntent(NoticeLinks.app(context))
            .setAutoCancel(false)
            .setPublicVersion(base(Channels.Finished).setContentTitle("NyX").build())
            .build()

    /** The one that has to be there while the link is kept open. */
    fun connection(macName: String?, word: String): Notification {
        return base(Channels.Connection)
            .setColor(colors.muted.toArgb())
            .setContentTitle(if (macName == null) word else "$word to $macName")
            .setPublicVersion(base(Channels.Connection).setContentTitle(word).build())
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(NoticeLinks.app(context))
            .setGroup("connection")
            .setShowWhen(false)
            .setOngoing(true)
            .setSilent(true)
            .build()
    }

    private fun base(channel: String) = NotificationCompat.Builder(context, channel)
        .setSmallIcon(R.drawable.ic_notification)

    private val colors
        get() = when (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) {
            Configuration.UI_MODE_NIGHT_YES -> DarkColors
            else -> LightColors
        }

    private fun group(macName: String) = "mac:$macName"
}

val Notice.target: OpenRequest get() = if (isAgent) OpenRequest.Agent(window, tab, pane) else OpenRequest.Terminal(window, tab, pane)

val Notice.channel: String get() = if (says is Says.Asks) Channels.Answer else Channels.Finished

/** Finished work comes in silently. What needs the user, or went wrong, is heard. */
private val Notice.hasSound: Boolean get() = says is Says.Asks || says is Says.StoppedWithError

/** All of it, for the opened notification: the text, the command in the letters of a terminal, the remark. */
private fun NoticeText.whole(): CharSequence = SpannableStringBuilder(text.orEmpty()).apply {
    fun line(content: String, span: Any) {
        append("\n")
        append(content, span, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    command?.let { line(it, TypefaceSpan("monospace")) }
    remark?.let { line(it, StyleSpan(Typeface.BOLD)) }
}
