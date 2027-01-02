package dev.nyx.android.notify

import android.annotation.SuppressLint
import android.app.Notification
import android.content.Context
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import dev.nyx.android.R
import dev.nyx.android.council.needLine
import dev.nyx.android.design.LightColors
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NeedKind
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.words.ResourceWords
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/**
 * One notification for each Council that waits for the person. What it waits for next takes the place of what it waited
 * for before, and it goes when nothing does. Nothing can be approved from one: nobody should approve what they have not
 * read. Everything here runs on the main thread.
 */
class CouncilNotices(private val context: Context, private val settings: SettingsStore, private val locked: () -> Boolean) {
    private val compat = NotificationManagerCompat.from(context)
    private val memory = context.getSharedPreferences("council_notices", Context.MODE_PRIVATE)
    private val words = ResourceWords(context.resources)

    /** [about] is the title of the point, or the name of the agent. */
    private class Up(val entry: CouncilEntry, val about: String?)

    private val up = mutableMapOf<String, Up>()
    private val inView = mutableListOf<String>()

    /** A page of the Council is in view. */
    fun open(council: String) {
        inView += council
        up.remove(council)
        compat.cancel(tag(council), NoticeBoard.COUNCIL)
    }

    fun left(council: String) {
        inView -= council
    }

    /** Tells of what comes through [link], for as long as this runs. */
    suspend fun follow(link: CouncilLink) = link.councils.collectLatest { told ->
        // What is old because the link is down was told when it was new.
        if (told !is Loaded.Ready || told.stale) return@collectLatest
        delay(SETTLE_MS)
        val waiting = told.value.filter { it.need != null && !it.closed }
        (up.keys - waiting.map { it.id }.toSet()).forEach(::end)
        // Something that is over can be needed anew.
        memory.edit { (memory.all.keys - waiting.map { it.id }.toSet()).forEach { remove(it) } }
        for (entry in waiting) {
            if (memory.getString(entry.id, null) == entry.what()) continue
            val about = about(link, entry)
            memory.edit { putString(entry.id, entry.what()) }
            if (entry.id in inView || !settings.settings.value.notifications.allow(entry)) {
                end(entry.id)
                continue
            }
            up[entry.id] = Up(entry, about)
            post(entry.id, alert = true)
        }
    }

    /** The list names the point only by its number. Its words are read for the one that is told of, and not waited for long. */
    private suspend fun about(link: CouncilLink, entry: CouncilEntry): String? {
        val need = entry.need ?: return null
        if (need.on == null && need.kind !in setOf(NeedKind.QUESTION, NeedKind.VOUCH, NeedKind.LOST)) return null
        val view: CouncilView = withTimeoutOrNull(ABOUT_MS) { link.council(entry.id, need.branch).first { it is Loaded.Ready && it.value.seq >= entry.seq } }?.valueOrNull() ?: return null
        return view.row(need.on)?.title ?: view.needs.find { it.kind == need.kind }?.let { it.question ?: it.who }
    }

    private fun CouncilEntry.what() = "${need?.kind} ${need?.on} ${need?.branch}"

    private fun end(council: String) {
        up.remove(council)
        compat.cancel(tag(council), NoticeBoard.COUNCIL)
    }

    fun clear() {
        up.keys.toList().forEach(::end)
        // Also those from before the app was started again.
        compat.activeNotifications.filter { it.id == NoticeBoard.COUNCIL }.forEach { compat.cancel(it.tag, it.id) }
    }

    /** The phone was locked or unlocked. What was swept away stays away. */
    fun redraw() {
        val there = compat.activeNotifications.filter { it.id == NoticeBoard.COUNCIL }.mapNotNullTo(HashSet()) { it.tag }
        up.keys.filter { tag(it) in there }.forEach { post(it, alert = false) }
    }

    @SuppressLint("MissingPermission") // Asked for right here. Without it there is simply nothing in the shade.
    private fun post(council: String, alert: Boolean) {
        val shown = up[council] ?: return
        if (compat.areNotificationsEnabled()) compat.notify(tag(council), NoticeBoard.COUNCIL, build(shown, alert))
    }

    private fun build(up: Up, alert: Boolean): Notification {
        val public = base(up.entry).setContentTitle(context.getString(R.string.council_notice_public))
        val open = settings.settings.value.notifications.questionsOnLockScreen
        if (locked() && !open) return public.build()
        val kind = up.entry.need?.kind.orEmpty()
        val who = up.about.takeIf { kind in setOf(NeedKind.QUESTION, NeedKind.VOUCH, NeedKind.LOST) }
        val line = needLine(kind, up.about.takeIf { who == null }, who, words)
        return base(up.entry)
            .setContentTitle(if (kind == NeedKind.LOST || kind == NeedKind.APPROVE || kind == NeedKind.REVEAL) line else context.getString(R.string.council_notice, line))
            .setContentText(up.entry.title)
            .setVisibility(if (open) NotificationCompat.VISIBILITY_PUBLIC else NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public.build())
            .setOnlyAlertOnce(!alert)
            .build()
    }

    private fun base(entry: CouncilEntry): NotificationCompat.Builder {
        val kind = entry.need?.kind
        val open = NoticeLinks.open(context, OpenRequest.Council(entry.id, entry.need?.branch))
        return NotificationCompat.Builder(context, if (kind == NeedKind.LOST) Channels.Finished else Channels.Answer)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor((settings.settings.value.theme.named?.colors ?: LightColors).accent.toArgb())
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setContentIntent(open)
            .setSilent(kind == NeedKind.REVEAL)
            .setAutoCancel(true)
            .addAction(0, context.getString(R.string.council_notice_open), open)
            .addAction(0, context.getString(R.string.council_notice_later), NoticeLinks.councilLater(context, entry.id))
    }

    /** The person wants to see to it later: it is told again only when it waits for something else. */
    fun later(council: String) = end(council)

    companion object {
        const val SETTLE_MS = 400L
        private const val ABOUT_MS = 5_000L

        fun tag(council: String) = "council $council"
    }
}

private fun NotificationChoices.allow(entry: CouncilEntry): Boolean = if (entry.need?.kind == NeedKind.LOST) stopsWithError else needsAnswer
