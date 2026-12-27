package dev.nyx.android.notify

import android.content.Context
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationManagerCompat
import dev.nyx.android.R

object Channels {
    const val Answer = "answer"
    const val Finished = "finished"
    const val Connection = "connection"
    const val Pictures = "pictures"

    /** Creating a channel that exists changes nothing the user has set for it. */
    fun create(context: Context) = NotificationManagerCompat.from(context).createNotificationChannelsCompat(
        listOf(
            channel(
                Answer,
                NotificationManagerCompat.IMPORTANCE_HIGH,
                context.getString(R.string.notice_channel_answer),
                context.getString(R.string.notice_channel_answer_text),
            ),
            channel(
                Finished,
                NotificationManagerCompat.IMPORTANCE_DEFAULT,
                context.getString(R.string.notice_channel_finished),
                context.getString(R.string.notice_channel_finished_text),
            ),
            channel(
                Pictures,
                NotificationManagerCompat.IMPORTANCE_LOW,
                context.getString(R.string.notice_channel_pictures),
                context.getString(R.string.notice_channel_pictures_text),
            ),
            channel(
                Connection,
                NotificationManagerCompat.IMPORTANCE_MIN,
                context.getString(R.string.notice_channel_link),
                context.getString(R.string.notice_channel_link_text),
                badge = false,
            ),
        ),
    )

    private fun channel(id: String, importance: Int, name: String, about: String, badge: Boolean = true) =
        NotificationChannelCompat.Builder(id, importance).setName(name).setDescription(about).setShowBadge(badge).build()
}
