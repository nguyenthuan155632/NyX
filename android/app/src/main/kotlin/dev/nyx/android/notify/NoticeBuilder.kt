package dev.nyx.android.notify

import android.app.Notification
import android.content.Context
import android.content.res.Configuration
import android.graphics.Typeface
import android.os.Build
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import androidx.core.os.bundleOf
import dev.nyx.android.R
import dev.nyx.android.design.DarkColors
import dev.nyx.android.design.LightColors
import dev.nyx.android.link.LinkState
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.settings.ThemeChoice
import dev.nyx.android.words.ResourceWords
import dev.nyx.android.words.Words
import dev.nyx.android.words.inEnglish

/** What is happening to a notice, beyond what it says. */
sealed interface Phase {
    data object Plain : Phase

    /** [typed] is there when the answer is no button. */
    data class Sending(val label: String, val typed: String? = null) : Phase

    /** [answer] is the one that did not arrive. */
    data class Failed(
        val answer: NoticeAction.Answer,
        val why: String? = null,
        /** It was on its way, and nobody knows whether it arrived. */
        val unsure: Boolean = false,
    ) : Phase

    /** The link is down, so the question cannot be answered. */
    data object Offline : Phase
}

/** What a notice that is being answered keeps with it, for the app that finds it after the system ended the one before. */
data class LeftSending(val name: String, val questionKey: String, val typed: String?) {
    fun asExtras() = bundleOf(NAME to name, QUESTION to questionKey, TYPED to typed)

    companion object {
        const val NAME = "dev.nyx.android.sending"
        private const val QUESTION = "dev.nyx.android.question"
        private const val TYPED = "dev.nyx.android.typed"

        fun of(shown: Notification): LeftSending? {
            val name = shown.extras.getString(NAME) ?: return null
            return LeftSending(name, shown.extras.getString(QUESTION).orEmpty(), shown.extras.getString(TYPED))
        }
    }
}

fun Notice.words(phase: Phase, choices: NotificationChoices, words: Words): NoticeText = when (phase) {
    Phase.Plain -> words(choices, words)
    is Phase.Sending -> sendingWords(phase.label, question, words)
    is Phase.Failed -> failedWords(name, question, phase, words)
    Phase.Offline -> offlineWords(name, words)
}

private val NoticeAction.answers get() = this is NoticeAction.Answer || this is NoticeAction.SendAgain || this is NoticeAction.Reply

private val Notice.question: String? get() = (says as? Says.Asks)?.question

/** Turns notices into the notifications of Android. */
class NoticeBuilder(private val context: Context, private val theme: () -> ThemeChoice) {
    private val words: Words get() = ResourceWords(context.inEnglish().resources)

    /** [hidden] shows no more than a locked phone may tell, whatever the phone is set to. */
    fun build(
        notice: Notice,
        macName: String,
        choices: NotificationChoices,
        phase: Phase = Phase.Plain,
        alert: Boolean = true,
        hidden: Boolean = false,
        locked: Boolean = false,
        run: String? = null,
    ): Notification {
        val public = compose(notice, notice.publicWords(words))
        val said = notice.words(phase, choices, words)
        // Before Android 12 a locked phone does not ask to be unlocked for a button.
        val buttons = if (locked && Build.VERSION.SDK_INT < Build.VERSION_CODES.S) said.actions.filterNot { it.answers } else said.actions
        val shown = if (hidden) public else compose(notice, said.copy(actions = buttons)).setSubText(notice.place)
        if (!hidden && phase is Phase.Sending) shown.setProgress(0, 0, true)
        if (phase is Phase.Sending) shown.addExtras(LeftSending(notice.name, notice.questionKey, phase.typed).asExtras())
        if (run != null) shown.addExtras(bundleOf(RUN to run))
        shown.addExtras(bundleOf(WHO to notice.name))
        val lockScreen =
            if (choices.questionsOnLockScreen) NotificationCompat.VISIBILITY_PUBLIC else NotificationCompat.VISIBILITY_PRIVATE
        return shown
            .setGroup(group(macName))
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setVisibility(lockScreen)
            .setPublicVersion(compose(notice, notice.publicWords(words)).build())
            .setOnlyAlertOnce(!alert)
            .setSilent(!notice.hasSound)
            .setAutoCancel(notice.says !is Says.Asks)
            .build()
    }

    /** What the Mac called its run when it asked what is [shown]. */
    fun runOf(shown: Notification): String? = shown.extras.getString(RUN)

    /** The same as [shown], from before the app was started again, while the Mac is waited for to send [answer]. [shown] stays as it is. */
    fun sending(shown: Notification, questionKey: String, answer: NoticeAction.Answer): Notification = Notification.Builder.recoverBuilder(context, shown.clone())
        .setContentTitle(words.text(R.string.notice_sending, answer.label))
        .setProgress(0, 0, true)
        .setOnlyAlertOnce(true)
        // The system may end this app too before the Mac is there.
        .addExtras(LeftSending(shown.extras.getString(WHO) ?: words.text(R.string.agent_unnamed), questionKey, (answer.gives as? Gives.Text)?.text).asExtras())
        .build()
        // The builder leaves those that were there.
        .apply { actions = null }

    /** What was [shown] as on its way when the system ended the app, with word that nobody knows whether it arrived. */
    fun notSure(shown: Notification, left: LeftSending): Notification = words.text(R.string.notice_look_first, left.name).let { text ->
        Notification.Builder.recoverBuilder(context, shown)
            .setContentTitle(words.text(R.string.notice_not_sure))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setProgress(0, 0, false)
            .setOnlyAlertOnce(false)
            .build()
            .apply { extras.remove(LeftSending.NAME) }
    }

    /** The same as [shown], from before the app was started again, with word that the answer to it did not arrive. */
    fun notSent(shown: Notification): Notification = Notification.Builder.recoverBuilder(context, shown)
        .setContentTitle(words.text(R.string.notice_not_sent))
        .setOnlyAlertOnce(false)
        .build()

    private fun compose(notice: Notice, says: NoticeText): NotificationCompat.Builder {
        val builder = base(notice.channel)
            .setColor(if (notice.says is Says.Asks) colors.accent.toArgb() else colors.muted.toArgb())
            .setContentTitle(says.title)
            .setContentText(says.line(words))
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
        if (says.text != null) builder.setStyle(NotificationCompat.BigTextStyle().bigText(says.whole()))
        if (notice.since != null) builder.setWhen(notice.since * 1000).setShowWhen(true)
        for (action in says.actions) builder.addAction(button(notice, action))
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
        val button = NotificationCompat.Action.Builder(0, action.label(words), intent).setAllowGeneratedReplies(false)
        // An answer makes something happen on the Mac, so a locked phone asks to be unlocked first.
        if (action.answers) button.setAuthenticationRequired(true)
        if (action is NoticeAction.Reply) {
            button.addRemoteInput(RemoteInput.Builder(NoticeLinks.ReplyKey).setLabel(words.text(R.string.notice_type_answer)).build())
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
        }
        return button.build()
    }

    /** Android folds the notices of one Mac together under this one. It makes no sound itself. */
    fun summary(macName: String, notices: Collection<Notice>): Notification =
        base(if (notices.any { it.says is Says.Asks }) Channels.Answer else Channels.Finished)
            .setColor(colors.accent.toArgb())
            .setContentTitle(words.text(R.string.app_name))
            .setSubText(macName)
            .setGroup(group(macName))
            .setGroupSummary(true)
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setOnlyAlertOnce(true)
            .setContentIntent(NoticeLinks.app(context))
            .setAutoCancel(false)
            .setPublicVersion(base(Channels.Finished).setContentTitle(words.text(R.string.app_name)).build())
            .build()

    /** The one that has to be there while the link is kept open. */
    fun connection(link: LinkState): Notification {
        return base(Channels.Connection)
            .setColor(colors.muted.toArgb())
            .setContentTitle(link.connectionLine(link.pairedMac, words))
            .setPublicVersion(base(Channels.Connection).setContentTitle(link.connectionLine(null, words)).build())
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

    /** Notifications lie on a ground of the system, so only a named theme has a say here. */
    private val colors
        get() = theme().named?.colors ?: when (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) {
            Configuration.UI_MODE_NIGHT_YES -> DarkColors
            else -> LightColors
        }

    private fun group(macName: String) = "mac:$macName"

    private companion object {
        const val RUN = "dev.nyx.android.run"
        const val WHO = "dev.nyx.android.who"
    }
}

/** A dialog is only in the terminal. */
val Notice.target: OpenRequest get() = if (isAgent && (says as? Says.Asks)?.dialog != true) OpenRequest.Agent(window, tab, pane) else OpenRequest.Terminal(window, tab, pane)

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
