package dev.nyx.android.notify

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.os.SystemClock
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.getSystemService
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.WaitingAsks
import dev.nyx.android.link.real.NotDone
import dev.nyx.android.settings.SettingsStore
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** A notice with what is happening to it. [run] is what the Mac called its run then: after another one the pane is another. */
data class Posted(val notice: Notice, val phase: Phase = Phase.Plain, val run: String? = null)

/**
 * The notifications that are up, and the answers given from them. [LinkService] feeds it with changes, the
 * buttons come in through [NoticeReceiver]. Everything here runs on the main thread.
 */
class NoticeBoard(
    context: Context,
    private val link: NyxLink,
    private val asks: WaitingAsks,
    private val settings: SettingsStore,
    /**
     * Takes an answer that was typed on a notification, did not arrive, and has no question any more. Unsure is that it did
     * not. The run is that of the question.
     */
    private val keep: (pane: Long, text: String, unsure: Boolean, run: String?) -> Unit = { _, _, _, _ -> },
) {
    private val compat = NotificationManagerCompat.from(context)
    private val manager = checkNotNull(context.getSystemService<NotificationManager>())
    private val builder = NoticeBuilder(context) { settings.settings.value.theme }
    private val posted = mutableMapOf<Long, Posted>()

    /** When a question of a pane was first shown. It may have come under a finger that was on its way to the one before. */
    private val rose = mutableMapOf<Long, Long>()

    /** The answers that are on their way, or wait for the Mac to go, by the pane and its question. */
    private val going = mutableMapOf<Pair<Long, String>, Gives>()

    /** What the Mac sends with a picture. It is no notice of a pane, and has a notification of its own. */
    val notes = NoteNotices(context, settings) { locked }

    /** What waits for the person in the Councils. */
    val councils = CouncilNotices(context, settings) { locked }

    /** The pane whose terminal or conversation is on the screen, set by the screen itself. */
    val openPane = MutableStateFlow<Long?>(null)

    /** Where a tapped notification leads. The main screen goes there and sets it back to null. */
    val request = MutableStateFlow<OpenRequest?>(null)

    private val _card = MutableStateFlow<Posted?>(null)

    /** What the app itself shows of an answer under way, when the user comes in while it is. */
    val card: StateFlow<Posted?> = _card.asStateFlow()

    /** The phone is locked: notices keep their content to themselves. */
    var locked = false
        set(value) {
            if (field == value) return
            field = value
            redraw()
            notes.redraw()
            councils.redraw()
        }

    init {
        Channels.create(context)
    }

    fun snapshot() = Snapshot(link.workspace.value, asks.asks.value)

    /** [first] is the first snapshot since the app started. What is still up from before then stays quiet. */
    fun apply(changes: List<NoticeChange>, first: Boolean = false) {
        if (first) clearOutdated()
        for (change in changes) when (change) {
            is NoticeChange.Clear -> clear(change.pane)
            is NoticeChange.Raise -> {
                val alert = change.alert && !(first && isUp(change.pane))
                if (alert) rose[change.pane] = SystemClock.uptimeMillis()
                put(Posted(change.notice, run = link.run.value.word), alert)
            }
        }
    }

    fun clear(pane: Long) {
        posted.remove(pane)?.let(::rescue)
        if (_card.value?.notice?.pane == pane) _card.value = null
        compat.cancel(tag(pane), NOTICE)
        updateSummary()
    }

    /** None of the panes is there any more. */
    fun clearPanes() = posted.keys.toList().forEach(::clear)

    private fun rescue(item: Posted) {
        val failed = item.phase as? Phase.Failed ?: return
        val typed = failed.answer.gives as? Gives.Text ?: return
        keep(item.notice.pane, typed.text, failed.unsure, item.run)
    }

    fun clearAll() {
        manager.activeNotifications.filter { it.id == NOTICE }.forEach { compat.cancel(it.tag, NOTICE) }
        posted.clear()
        _card.value = null
        request.value = null
        notes.clear()
        councils.clear()
        updateSummary()
    }

    /** The user went where a notice points to: what only informs has done its work. */
    fun opened(pane: Long) {
        val there = posted[pane] ?: return
        when {
            there.notice.says !is Says.Asks -> clear(pane)
            there.phase == Phase.Offline -> _card.value = there
            // To look is all that is left to do about it, and that is what they do now.
            (there.phase as? Phase.Failed)?.unsure == true -> dismissCard()
        }
    }

    /** Swept away: it does not come back with the next redraw. An answer under way still tells how it ended. */
    fun dismissed(pane: Long) {
        if (posted[pane]?.phase is Phase.Sending) return
        posted.remove(pane)?.let(::rescue)
        updateSummary()
    }

    fun dismissCard() {
        _card.value = null
    }

    /** Draws what is up once more, after a setting or the lock changed. [all] also brings back what is not up. */
    fun redraw(all: Boolean = false) {
        for (item in posted.values.toList()) when {
            item.notice.says is Says.Asks && !choices.needsAnswer -> clear(item.notice.pane)
            all || isUp(item.notice.pane) -> show(item, alert = false)
        }
        updateSummary()
    }

    /** The link has been down for a while. Nothing can be answered until [online]. */
    fun offline() = turn(from = Phase.Plain, to = Phase.Offline)

    fun online() {
        if (_card.value?.phase == Phase.Offline) _card.value = null
        turn(from = Phase.Offline, to = Phase.Plain)
    }

    private fun turn(from: Phase, to: Phase) {
        for (item in posted.values.toList()) {
            if (item.notice.says !is Says.Asks || item.phase != from) continue
            val turned = item.copy(phase = to)
            posted[item.notice.pane] = turned
            if (isUp(item.notice.pane)) show(turned, alert = false)
        }
    }

    /** Sends an answer given on a notification, and shows how it goes there. */
    suspend fun answer(pane: Long, questionKey: String, answer: NoticeAction.Answer) {
        val question = pane to questionKey
        val run = posted[pane]?.run ?: shown(pane)?.let(builder::runOf) ?: link.run.value.word
        going[question]?.let { first ->
            // Pressed again while nothing seemed to happen. One question gets one answer.
            if (answer.gives is Gives.Text && answer.gives != first) keep(pane, answer.gives.text, false, run)
            return
        }
        going[question] = answer.gives
        try {
            give(pane, questionKey, answer, run)
        } finally {
            going -= question
        }
    }

    private suspend fun give(pane: Long, questionKey: String, answer: NoticeAction.Answer, run: String?) {
        if (!knowsPanes()) {
            val shown = shown(pane)
            if (shown != null) post(tag(pane), builder.sending(shown, questionKey, answer))
            if (!learnsPanes()) return notReached(pane, answer, shown, run)
        }
        val notice = snapshot().answerable(pane, questionKey)
        if (notice == null) {
            // Whoever typed it began before the question went, or the app was started for it and knows of none yet.
            val typed = (answer.gives as? Gives.Text)?.text
            // One that failed before is kept as its notice goes.
            if (typed != null && (posted[pane]?.phase as? Phase.Failed)?.answer?.gives != answer.gives) keep(pane, typed, false, run)
            return showCurrent(pane)
        }
        if (answer.gives !is Gives.Text && SystemClock.uptimeMillis() - (rose[pane] ?: 0) < RISE_MS) return showCurrent(pane)
        if (link.state.value !is LinkState.Connected) {
            put(Posted(notice, Phase.Failed(answer), run), alert = true)
            return link.retry()
        }
        put(Posted(notice, Phase.Sending(answer.label, (answer.gives as? Gives.Text)?.text), run), alert = false)
        val refusal = MutableStateFlow<Refusal?>(null)
        send(notice, answer.gives) { why, unsure -> refusal.value = Refusal(why, unsure) }.onFailure { why ->
            val failed = Posted(notice, Phase.Failed(answer, why.message, unsure = (why as? NotDone)?.unsure == true), run)
            // Without its question there is no place to say it, but what was typed is kept all the same.
            if (posted[pane]?.phase is Phase.Sending) put(failed, alert = true) else rescue(failed)
            return
        }
        val arrived = withTimeoutOrNull(ARRIVE_MS) {
            combine(link.workspace, asks.asks, link.state, refusal) { workspace, details, state, why ->
                when {
                    why != null -> false
                    Snapshot(workspace, details).waitingNotices().none { it.asksTheSameAs(notice) } -> workspace != null
                    state !is LinkState.Connected -> false
                    else -> null
                }
            }.first { it != null }
        }
        // Another change may have taken the place of the notice meanwhile, and that one counts.
        if (posted[pane]?.phase !is Phase.Sending) return
        if (arrived == true) clear(pane) else put(Posted(notice, Phase.Failed(answer, refusal.value?.why, unsure = refusal.value?.unsure != false), run), alert = true)
    }

    /**
     * The system ended the app and started it again, and its notifications stayed up: what they ask is only known once the
     * Mac has said it.
     */
    private fun knowsPanes() = link.workspace.value != null || !link.state.value.isPaired

    /** False when the Mac is not there to say it. */
    private suspend fun learnsPanes(): Boolean {
        val known = withTimeoutOrNull(ARRIVE_MS) {
            combine(link.workspace, link.state) { workspace, state ->
                when {
                    workspace != null || !state.isPaired -> true
                    state is LinkState.Connected || (state as? LinkState.Reconnecting)?.tried == false -> null
                    else -> false
                }
            }.first { it != null }
        }
        // The service draws what waits first.
        if (known == true) delay(2 * LinkService.SETTLE_MS)
        return known == true
    }

    /** Nothing is known of the notice but how it looks, so it stays as it is and says that the answer did not arrive. */
    private fun notReached(pane: Long, answer: NoticeAction.Answer, shown: Notification?, run: String?) {
        (answer.gives as? Gives.Text)?.let { keep(pane, it.text, false, run) }
        if (shown != null) post(tag(pane), builder.notSent(shown))
        link.retry()
    }

    /** The system ended the app while answers were on their way. The Mac knows what became of them, when it is there. */
    suspend fun endLeftSending() {
        val left = manager.activeNotifications.filter { it.id == NOTICE && posted.keys.none { pane -> tag(pane) == it.tag } }
            .mapNotNull { up -> LeftSending.of(up.notification)?.let { up to it } }
            // One that was given since the app is back is on its way now.
            .filter { (up, sending) -> going.keys.none { (pane, question) -> tag(pane) == up.tag && question == sending.questionKey } }
        if (left.isEmpty()) return
        val known = knowsPanes() || learnsPanes()
        for ((up, sending) in left) {
            val pane = up.tag.substringAfter(':').toLongOrNull() ?: continue
            // What is asked no more was answered, and the service has taken it down.
            if (known && snapshot().waitingNotices().none { it.pane == pane && it.questionKey == sending.questionKey }) continue
            sending.typed?.let { keep(pane, it, true, builder.runOf(up.notification)) }
            if (!known) shown(pane)?.let { post(up.tag, builder.notSure(it, sending)) }
        }
    }

    private fun shown(pane: Long): Notification? = manager.activeNotifications.find { it.tag == tag(pane) && it.id == NOTICE }?.notification

    private class Refusal(val why: String, val unsure: Boolean)

    /** Through the conversation, by the id of the ask. A question that is only known by its words gets a line of text. */
    private suspend fun send(notice: Notice, gives: Gives, refused: (String, Boolean) -> Unit): Result<Unit> {
        val ask = (notice.says as? Says.Asks)?.ask
        val answers = asks.answers(notice.pane)
        when (gives) {
            is Gives.Text -> return link.answer(notice.pane, gives.text)
            Gives.Approval -> if (ask != null) answers.approve(ask.id, refused)
            Gives.Denial -> if (ask != null) answers.deny(ask.id, refused)
            is Gives.Choice -> if (ask != null) answers.choose(ask.id, gives.index, refused)
        }
        return Result.success(Unit)
    }

    /** The question the user answered is no longer the one that is asked. */
    private fun showCurrent(pane: Long) {
        val current = snapshot().waitingNotices().find { it.pane == pane }
        if (current == null) clear(pane) else put(Posted(current, run = link.run.value.word), alert = false)
    }

    private fun put(item: Posted, alert: Boolean) {
        val pane = item.notice.pane
        val before = posted.put(pane, item)
        // The same answer goes once more, or this is about something else.
        if (before != null && item.phase == Phase.Plain) rescue(before)
        when {
            item.phase is Phase.Sending || item.phase is Phase.Failed -> _card.value = item
            _card.value?.notice?.pane == pane -> _card.value = null
        }
        show(item, alert)
        updateSummary()
    }

    private fun show(item: Posted, alert: Boolean) {
        val hidden = locked && !choices.questionsOnLockScreen
        post(tag(item.notice.pane), builder.build(item.notice, macName, choices, item.phase, alert, hidden, locked, item.run))
    }

    private fun updateSummary() {
        if (posted.isEmpty()) compat.cancel(SUMMARY_TAG, SUMMARY) else {
            post(SUMMARY_TAG, builder.summary(macName, posted.values.map { it.notice }), SUMMARY)
        }
    }

    /** Questions left over from before the app was stopped that nobody asks any more. */
    private fun clearOutdated() {
        val waiting = snapshot().waitingNotices().map { tag(it.pane) }
        manager.activeNotifications
            .filter { it.id == NOTICE && it.notification.channelId == Channels.Answer && it.tag !in waiting }
            .forEach { compat.cancel(it.tag, NOTICE) }
    }

    @SuppressLint("MissingPermission") // Asked for right here. Without it there is simply nothing in the shade.
    private fun post(tag: String, notification: Notification, id: Int = NOTICE) {
        if (compat.areNotificationsEnabled()) compat.notify(tag, id, notification)
    }

    private fun isUp(pane: Long) = manager.activeNotifications.any { it.tag == tag(pane) && it.id == NOTICE }

    private fun tag(pane: Long) = "pane:$pane"

    private val choices get() = settings.settings.value.notifications

    private val macName get() = link.state.value.pairedMac ?: "Mac"

    companion object {
        const val CONNECTION = 1
        const val NOTICE = 2
        const val SUMMARY = 3
        const val NOTE = 4
        const val COUNCIL = 5
        private const val SUMMARY_TAG = "mac"

        /** An answer that has not changed the pane by then did not arrive. */
        const val ARRIVE_MS = 8_000L

        /** Nobody reads a question and answers it faster than this. */
        const val RISE_MS = 600L
    }
}
