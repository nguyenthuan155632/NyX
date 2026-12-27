package dev.nyx.android.notify

import android.app.Application
import android.os.Bundle
import androidx.core.app.RemoteInput
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** What comes out of the buttons again. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class NoticeReplyTest {
    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val notice = Notice(1, 2, 11, "web", "codex", Says.Asks("Which name?"), 5)

    @Test
    fun `a typed answer is read, trimmed, and shown as it was typed`() {
        val intent = shadowOf(NoticeLinks.reply(app, notice)).savedIntent
        val inputs = arrayOf(RemoteInput.Builder(NoticeLinks.ReplyKey).build())
        RemoteInput.addResultsToIntent(inputs, intent, Bundle().apply { putString(NoticeLinks.ReplyKey, " login \n") })
        val typed = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(NoticeLinks.ReplyKey)?.toString()
        assertEquals(
            NoticeLinks.Press.Answer(11, notice.questionKey, NoticeAction.Answer("login", Gives.Text("login"))),
            NoticeLinks.press(intent, typed),
        )
        assertNull(NoticeLinks.press(intent, "  "))
    }

    @Test
    fun `every button keeps its own answer`() {
        val yes = NoticeAction.Answer("Approve", Gives.Approval)
        val no = NoticeAction.Answer("Deny", Gives.Denial)
        val first = NoticeAction.Answer("Again", Gives.Choice(0))
        val second = NoticeAction.Answer("Again", Gives.Choice(1))
        val all = listOf(yes, no, first, second)
        val intents = all.map { NoticeLinks.answer(app, notice, it) }
        val read = intents.map { (NoticeLinks.press(shadowOf(it).savedIntent, null) as NoticeLinks.Press.Answer).answer }
        assertEquals(all, read)
    }
}
