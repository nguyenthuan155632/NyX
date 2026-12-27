package dev.nyx.android.notify

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import dev.nyx.android.NyxApplication
import dev.nyx.android.notify.NoticeLinks.Press
import kotlinx.coroutines.launch

/** The buttons of the notifications. */
class NoticeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val typed = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(NoticeLinks.ReplyKey)?.toString()
        val container = (context.applicationContext as NyxApplication).container
        when (val press = NoticeLinks.press(intent, typed)) {
            // An empty reply: drawing the notice again ends the waiting mark Android puts on it.
            null -> container.notices.redraw()
            Press.CheckNow -> container.link.retry()
            is Press.Dismissed -> container.notices.dismissed(press.pane)
            is Press.Answer -> {
                val pending = goAsync()
                container.scope.launch {
                    try {
                        container.notices.answer(press.pane, press.questionKey, press.answer)
                    } finally {
                        // Null when the receiver was called without the system, as a test does.
                        pending?.finish()
                    }
                }
            }
        }
    }
}
