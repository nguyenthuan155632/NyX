package dev.nyx.android.notify

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.net.toUri
import dev.nyx.android.MainActivity

/** Where a notification leads in the app. */
sealed interface OpenRequest {
    val pane: Long

    /** The conversation of the agent in [pane]. */
    data class Agent(val window: Long, val tab: Long, override val pane: Long) : OpenRequest

    data class Terminal(val window: Long, val tab: Long, override val pane: Long) : OpenRequest

    /** The changed files. [pane] is the one whose notice led there. */
    data class Changes(override val pane: Long) : OpenRequest

    /** A Council, where what waits for the person stands first. It leads to no pane. */
    data class Council(val id: String, val branch: String? = null) : OpenRequest {
        override val pane: Long get() = -1
    }

    /** What the Mac sent, at the note with this [id]. It leads to no pane. */
    data class Note(val id: Long) : OpenRequest {
        override val pane: Long get() = -1
    }
}

/** Every intent of the notifications, made and read in this one place. */
object NoticeLinks {
    const val ReplyKey = "reply"

    private const val Ask = "dev.nyx.android.ANSWER"
    private const val Check = "dev.nyx.android.CHECK_NOW"
    private const val Swept = "dev.nyx.android.DISMISSED"
    private const val CouncilLater = "dev.nyx.android.COUNCIL_LATER"
    private const val CouncilId = "council"
    private const val Pane = "pane"
    private const val Question = "question"
    private const val Label = "label"
    private const val Kind = "kind"
    private const val Option = "option"

    private const val Approve = "approve"
    private const val Deny = "deny"
    private const val Choose = "choose"

    fun openIntent(context: Context, request: OpenRequest): Intent {
        val address = when (request) {
            is OpenRequest.Agent -> "nyx://open/agent/${request.window}/${request.tab}/${request.pane}"
            is OpenRequest.Terminal -> "nyx://open/terminal/${request.window}/${request.tab}/${request.pane}"
            is OpenRequest.Changes -> "nyx://open/changes/${request.pane}"
            is OpenRequest.Note -> "nyx://open/note/${request.id}"
            is OpenRequest.Council -> "nyx://open/council/" + listOfNotNull(request.id, request.branch).joinToString("/", transform = Uri::encode)
        }
        return Intent(Intent.ACTION_VIEW, address.toUri(), context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }

    /** What an intent of [openIntent] asks for, or null for any other one. */
    fun openRequest(intent: Intent?): OpenRequest? {
        val address = intent?.data?.takeIf { it.scheme == "nyx" && it.host == "open" } ?: return null
        // From the list of recent apps the last intent comes again, long after it was meant.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
        val place = address.pathSegments.firstOrNull()
        val names = address.pathSegments.drop(1)
        if (place == "council") return names.takeIf { it.size in 1..2 }?.let { OpenRequest.Council(it[0], it.getOrNull(1)) }
        val ids = names.map { it.toLongOrNull() ?: return null }
        return when {
            place == "agent" && ids.size == 3 -> OpenRequest.Agent(ids[0], ids[1], ids[2])
            place == "terminal" && ids.size == 3 -> OpenRequest.Terminal(ids[0], ids[1], ids[2])
            place == "changes" && ids.size == 1 -> OpenRequest.Changes(ids[0])
            place == "note" && ids.size == 1 -> OpenRequest.Note(ids[0])
            else -> null
        }
    }

    fun open(context: Context, request: OpenRequest): PendingIntent =
        PendingIntent.getActivity(context, 0, openIntent(context, request), UPDATE or PendingIntent.FLAG_IMMUTABLE)

    /** Opens the app where it was. */
    fun app(context: Context): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        UPDATE or PendingIntent.FLAG_IMMUTABLE,
    )

    fun answer(context: Context, notice: Notice, answer: NoticeAction.Answer): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        answerIntent(context, notice, button(answer)).putExtra(Label, answer.label).put(answer.gives),
        UPDATE or PendingIntent.FLAG_IMMUTABLE,
    )

    /** The system writes what was typed into this one, so it has to be open to change. */
    fun reply(context: Context, notice: Notice): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        answerIntent(context, notice, "reply"),
        UPDATE or if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0,
    )

    fun checkNow(context: Context): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(Check, null, context, NoticeReceiver::class.java),
        UPDATE or PendingIntent.FLAG_IMMUTABLE,
    )

    /** The user swept the notice of [pane] away. */
    fun dismissed(context: Context, pane: Long): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(Swept, "nyx://dismissed/$pane".toUri(), context, NoticeReceiver::class.java).putExtra(Pane, pane),
        UPDATE or PendingIntent.FLAG_IMMUTABLE,
    )

    /** The notice of [council] goes until something else waits there. */
    fun councilLater(context: Context, council: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(CouncilLater, "nyx://council-later/${Uri.encode(council)}".toUri(), context, NoticeReceiver::class.java).putExtra(CouncilId, council),
        UPDATE or PendingIntent.FLAG_IMMUTABLE,
    )

    // The address keeps the pending intents of different panes and buttons apart. Extras do not.
    private fun answerIntent(context: Context, notice: Notice, button: String): Intent =
        Intent(Ask, "nyx://answer/${notice.pane}/${Uri.encode(button)}".toUri(), context, NoticeReceiver::class.java)
            .putExtra(Pane, notice.pane)
            .putExtra(Question, notice.questionKey)

    /** Two options may have the same words. */
    private fun button(answer: NoticeAction.Answer): String =
        if (answer.gives is Gives.Choice) "${answer.gives.index} ${answer.label}" else answer.label

    private fun Intent.put(gives: Gives): Intent = when (gives) {
        Gives.Approval -> putExtra(Kind, Approve)
        Gives.Denial -> putExtra(Kind, Deny)
        is Gives.Choice -> putExtra(Kind, Choose).putExtra(Option, gives.index)
        is Gives.Text -> putExtra(Kind, ReplyKey).putExtra(ReplyKey, gives.text)
    }

    private fun gives(intent: Intent): Gives? = when (intent.getStringExtra(Kind)) {
        Approve -> Gives.Approval
        Deny -> Gives.Denial
        Choose -> intent.getIntExtra(Option, -1).takeIf { it >= 0 }?.let { Gives.Choice(it) }
        ReplyKey -> intent.getStringExtra(ReplyKey)?.let { Gives.Text(it) }
        else -> null
    }

    /** What the user pressed on a notification. */
    sealed interface Press {
        data class Answer(val pane: Long, val questionKey: String, val answer: NoticeAction.Answer) : Press
        data object CheckNow : Press
        data class Dismissed(val pane: Long) : Press
        data class CouncilLater(val council: String) : Press
    }

    /** [typed] is the text of a direct reply, if there was one. */
    fun press(intent: Intent, typed: String?): Press? = when (intent.action) {
        Check -> Press.CheckNow
        Swept -> Press.Dismissed(intent.getLongExtra(Pane, -1))
        CouncilLater -> intent.getStringExtra(CouncilId)?.let { Press.CouncilLater(it) }
        Ask -> {
            val gives = typed?.trim()?.let { Gives.Text(it) } ?: gives(intent)
            val question = intent.getStringExtra(Question)
            if (gives == null || gives == Gives.Text("") || question == null) {
                null
            } else {
                val label = intent.getStringExtra(Label) ?: (gives as? Gives.Text)?.text.orEmpty()
                Press.Answer(intent.getLongExtra(Pane, -1), question, NoticeAction.Answer(label, gives))
            }
        }
        else -> null
    }

    private const val UPDATE = PendingIntent.FLAG_UPDATE_CURRENT
}
