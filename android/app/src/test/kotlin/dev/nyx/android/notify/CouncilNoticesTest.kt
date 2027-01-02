package dev.nyx.android.notify

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.EntryNeed
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.fake.FakeCouncilLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.SampleCouncil
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class CouncilNoticesTest {
    private val app = ApplicationProvider.getApplicationContext<NyxApplication>()
    private val settings = app.container.settings
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val councils = MutableStateFlow<Loaded<List<CouncilEntry>>>(Loaded.Loading)
    private var locked = false
    private val board by lazy { CouncilNotices(app, settings) { locked } }

    private fun test(body: suspend TestScope.() -> Unit) = runTest {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val real = FakeCouncilLink(backgroundScope, FakeLink(backgroundScope)).apply { show(FakeCouncilLink.Scene.Discussing) }
        val link = object : CouncilLink by real {
            override val councils = this@CouncilNoticesTest.councils
        }
        backgroundScope.launch { board.follow(link) }
        body()
    }

    private fun TestScope.come(kind: String?, on: String? = null, id: String = SampleCouncil.ID, stale: Boolean = false) {
        val need = kind?.let { EntryNeed(it, on) }
        councils.value = Loaded.Ready(listOf(CouncilEntry(id, 1, "Make the phone edit reviews", need = need)), stale)
        advanceTimeBy(CouncilNotices.SETTLE_MS + 6_000)
        runCurrent()
    }

    private val up get() = manager.activeNotifications.find { it.id == NoticeBoard.COUNCIL }?.notification
    private val title get() = up?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    @Test
    fun `the question is told, leads to the Council, and cannot be answered there`() = test {
        come("decide", "d3")
        assertEquals("Council needs you: What is sent between phone and Mac?", title)
        assertEquals(Channels.Answer, up?.channelId)
        assertEquals(OpenRequest.Council(SampleCouncil.ID), NoticeLinks.openRequest(shadowOf(up?.contentIntent).savedIntent))
        assertEquals(listOf("Open", "Later"), up?.actions?.map { it.title.toString() })
    }

    @Test
    fun `what comes next takes its place, and nothing is left when nothing waits`() = test {
        come("decide", "d3")
        come("approve")
        assertEquals("The plan waits for your approval", title)
        assertEquals(1, manager.activeNotifications.count { it.id == NoticeBoard.COUNCIL })
        come(null)
        assertNull(up)
    }

    @Test
    fun `later means until something else waits`() = test {
        come("decide", "d3")
        val later = up!!.actions.last().actionIntent
        assertEquals(NoticeLinks.Press.CouncilLater(SampleCouncil.ID), NoticeLinks.press(shadowOf(later).savedIntent, null))
        board.later(SampleCouncil.ID)
        assertNull(up)
        councils.value = Loaded.Loading
        come("decide", "d3")
        assertNull("it was told", up)
        come("decide", "d5")
        assertEquals("Council needs you: Who sees a draft?", title)
        come(null)
        come("decide", "d5")
        assertEquals("Council needs you: Who sees a draft?", title)
    }

    @Test
    fun `nothing rings for what is in view, is old or is switched off`() = test {
        board.open(SampleCouncil.ID)
        come("decide", "d3")
        assertNull(up)
        board.left(SampleCouncil.ID)
        come("approve", stale = true)
        assertNull(up)
        settings.changeNotifications { it.copy(needsAnswer = false) }
        come("decide", "d5")
        assertNull(up)
        come("lost")
        assertEquals("An agent is gone", title)
        assertEquals(Channels.Finished, up?.channelId)
    }

    @Test
    fun `a locked phone keeps it to itself`() = test {
        locked = true
        come("decide", "d3")
        assertEquals("A Council needs you", title)
        locked = false
        board.redraw()
        assertEquals("Council needs you: What is sent between phone and Mac?", title)
        board.clear()
        assertNull(up)
    }

    @Test
    fun `the branch is part of where it leads`() {
        val request = OpenRequest.Council("cn_7k", "b/1")
        assertEquals(request, NoticeLinks.openRequest(NoticeLinks.openIntent(app, request)))
    }
}
