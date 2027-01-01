package dev.nyx.android.notify

import android.annotation.SuppressLint
import android.app.Notification
import android.content.Context
import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.decode
import dev.nyx.android.design.LightColors
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.settings.SettingsStore
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext

/**
 * One silent notification with the newest note of the Mac, and its picture. A later one takes its place, so that an
 * agent that shows every step fills no shade. Everything here runs on the main thread.
 */
class NoteNotices(
    private val context: Context,
    private val settings: SettingsStore,
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val now: () -> Long = System::currentTimeMillis,
    private val locked: () -> Boolean,
) {
    private val compat = NotificationManagerCompat.from(context)
    private val memory = context.getSharedPreferences("notes", Context.MODE_PRIVATE)

    private class Up(val note: PhoneNote, val picture: Bitmap?)

    private var up: Up? = null

    /** The user has the list of notes in view. */
    var open = false
        set(value) {
            field = value
            if (value) clear()
        }

    /** Tells about what comes through [look], for as long as this runs. */
    suspend fun follow(look: LookLink) = look.notes.collectLatest { notes ->
        // With a new connection all of them come again, one by one. Only the last counts.
        delay(SETTLE_MS)
        val newest = notes.firstOrNull() ?: return@collectLatest
        if (newest.id <= memory.getLong(TOLD, 0)) return@collectLatest
        val old = now() / 1000 - newest.at > OLD_S
        if (open || old || !settings.settings.value.notifications.progressPictures) return@collectLatest told(newest)
        val picture = newest.picture?.let { look.notePicture(newest.id, SIDE).valueOrNull() }
        val bitmap = picture?.let { withContext(work) { decode(it.bytes, SIDE)?.asAndroidBitmap() } }
        told(newest)
        // It may have been opened while the picture was on its way.
        if (open) return@collectLatest
        up = Up(newest, bitmap)
        post(alert = true)
    }

    private fun told(note: PhoneNote) = memory.edit { putLong(TOLD, note.id) }

    fun clear() {
        up = null
        compat.cancel(TAG, NoticeBoard.NOTE)
    }

    /** Swept away, so that the lock does not bring it back. */
    private val isUp get() = compat.activeNotifications.any { it.tag == TAG && it.id == NoticeBoard.NOTE }

    /** The phone was locked or unlocked. */
    fun redraw() {
        if (up != null && isUp) post(alert = false)
    }

    @SuppressLint("MissingPermission") // Asked for right here. Without it there is simply nothing in the shade.
    private fun post(alert: Boolean) {
        val shown = up ?: return
        if (compat.areNotificationsEnabled()) compat.notify(TAG, NoticeBoard.NOTE, build(shown, alert))
    }

    private fun build(up: Up, alert: Boolean): Notification {
        val public = base(up.note).setContentTitle(context.getString(R.string.notice_public_note))
        val open = settings.settings.value.notifications.questionsOnLockScreen
        if (locked() && !open) return public.build()
        val line = when {
            up.note.picture == null -> up.note.text
            up.note.text.isNullOrBlank() -> context.getString(R.string.notice_with_picture)
            else -> context.getString(R.string.notice_text_with_picture, up.note.text)
        }
        val full = base(up.note)
            .setContentTitle(up.note.title)
            .setContentText(line)
            .setVisibility(if (open) NotificationCompat.VISIBILITY_PUBLIC else NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public.build())
            .setOnlyAlertOnce(!alert)
        if (up.picture != null) {
            full.setLargeIcon(up.picture).setStyle(
                NotificationCompat.BigPictureStyle().bigPicture(up.picture).bigLargeIcon(null as Bitmap?).setSummaryText(up.note.text),
            )
        } else if (line != null) {
            full.setStyle(NotificationCompat.BigTextStyle().bigText(line))
        }
        return full.build()
    }

    private fun base(note: PhoneNote) = NotificationCompat.Builder(context, Channels.Pictures)
        .setSmallIcon(R.drawable.ic_notification)
        .setColor((settings.settings.value.theme.named?.colors ?: LightColors).accent.toArgb())
        .setCategory(NotificationCompat.CATEGORY_STATUS)
        .setContentIntent(NoticeLinks.open(context, OpenRequest.Note(note.id)))
        .setWhen(note.at * 1000)
        .setShowWhen(true)
        .setSilent(true)
        .setAutoCancel(true)

    companion object {
        const val TAG = "note"
        const val SETTLE_MS = 400L

        /** Enough for the width of a phone. */
        private const val SIDE = 1024
        private const val TOLD = "told"

        /** What is older than half a day when it gets here is no news. */
        private const val OLD_S = 12 * 3600
    }
}
