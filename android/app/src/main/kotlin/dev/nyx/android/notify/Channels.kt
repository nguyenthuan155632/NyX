package dev.nyx.android.notify

import android.content.Context
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationManagerCompat

object Channels {
    const val Answer = "answer"
    const val Finished = "finished"
    const val Connection = "connection"

    /** Creating a channel that exists changes nothing the user has set for it. */
    fun create(context: Context) = NotificationManagerCompat.from(context).createNotificationChannelsCompat(
        listOf(
            channel(
                Answer,
                NotificationManagerCompat.IMPORTANCE_HIGH,
                "Agent needs an answer",
                "An agent has a question and waits for you.",
            ),
            channel(
                Finished,
                NotificationManagerCompat.IMPORTANCE_DEFAULT,
                "Agent finished",
                "An agent finished or stopped with an error, or a long command ended.",
            ),
            channel(
                Connection,
                NotificationManagerCompat.IMPORTANCE_MIN,
                "Connection",
                "Keeps the link to your Mac open.",
                badge = false,
            ),
        ),
    )

    private fun channel(id: String, importance: Int, name: String, about: String, badge: Boolean = true) =
        NotificationChannelCompat.Builder(id, importance).setName(name).setDescription(about).setShowBadge(badge).build()
}
