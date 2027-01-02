package dev.nyx.android.notify

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import dev.nyx.android.NyxApplication
import dev.nyx.android.notify.NoticeLinks.Press
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The buttons of the notifications. */
class NoticeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val typed = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(NoticeLinks.ReplyKey)?.toString()
        val container = (context.applicationContext as NyxApplication).container
        when (val press = NoticeLinks.press(intent, typed)) {
            // An empty reply: drawing the notice again ends the waiting mark Android puts on it.
            null -> container.notices.redraw()
            Press.CheckNow -> container.link.retry()
            is Press.CouncilLater -> container.notices.councils.later(press.council)
            is Press.Dismissed -> container.notices.dismissed(press.pane)
            is Press.Answer -> {
                val pending = goAsync()
                val answering = container.scope.launch { container.notices.answer(press.pane, press.questionKey, press.answer) }
                // Null when the receiver was called without the system, as a test does.
                container.scope.launch { letGoAfter(answering) { pending?.finish() } }
            }
        }
    }
}

/**
 * Android calls an app that keeps a broadcast for ten seconds one that hangs, and a Mac may take longer to answer. So
 * [letGo] is called before that. [work] goes on: the link in the foreground keeps the app alive.
 */
internal suspend fun letGoAfter(work: Job, letGo: () -> Unit) {
    withTimeoutOrNull(HELD_MS) { work.join() }
    letGo()
}

internal const val HELD_MS = 5_000L
