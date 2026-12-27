package dev.nyx.android.notify

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.link.fake.FakePictures
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class NoteNoticesTest {
    private val app = ApplicationProvider.getApplicationContext<NyxApplication>()
    private val settings = app.container.settings
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val notes = MutableStateFlow<List<PhoneNote>>(emptyList())
    private var locked = false

    private val board by lazy { notices() }
    private fun notices() = NoteNotices(app, settings, Dispatchers.Unconfined, { NOW * 1000 }) { locked }

    private fun test(body: suspend TestScope.() -> Unit) = runTest {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val real = FakeLookLink(backgroundScope, FakeLink(backgroundScope), Dispatchers.Unconfined)
        val look = object : LookLink by real {
            override val notes = this@NoteNoticesTest.notes
            override suspend fun notePicture(note: Long, maxSide: Int): Loaded<PictureData> =
                Loaded.Ready(FakePictures.read(PictureRef("$note"), maxSide))
        }
        backgroundScope.launch { board.follow(look) }
        body()
    }

    private fun TestScope.come(vararg ids: Long, at: Long = NOW) {
        notes.value = ids.sortedDescending().map { PhoneNote(it, "note $it", "text", at = at, picture = PhoneNote.Size(1600, 1000)) }
        advanceTimeBy(NoteNotices.SETTLE_MS + 100)
        runCurrent()
    }

    private val up get() = manager.activeNotifications.find { it.tag == NoteNotices.TAG }?.notification
    private val title get() = up?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    @Test
    fun `the newest is up with its picture, silent, in its own channel`() = test {
        come(1, 2, 3)
        assertEquals("note 3", title)
        assertEquals("text (with a picture)", up?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(Channels.Pictures, up?.channelId)
        assertEquals(NotificationManager.IMPORTANCE_LOW, manager.getNotificationChannel(Channels.Pictures).importance)
        assertNotNull(up?.extras?.get(Notification.EXTRA_PICTURE))
        val leads = shadowOf(up?.contentIntent).savedIntent
        assertEquals(OpenRequest.Note(3), NoticeLinks.openRequest(leads))
    }

    @Test
    fun `one that was told is not told again after a new connection`() = test {
        come(1, 2)
        board.clear()
        come()
        come(1, 2)
        assertNull(up)
        come(1, 2, 3)
        assertEquals("note 3", title)
    }

    @Test
    fun `nothing is told while the list is open`() = test {
        come(1)
        board.open = true
        assertNull("opening the list clears it", up)
        come(1, 2)
        assertNull(up)
        board.open = false
        come(1, 2, 3)
        assertEquals("note 3", title)
    }

    @Test
    fun `not when it is switched off, nor long after`() = test {
        settings.changeNotifications { it.copy(progressPictures = false) }
        come(1)
        assertNull(up)
        settings.changeNotifications { it.copy(progressPictures = true) }
        come(1, 2, at = NOW - 13 * 3600)
        assertNull(up)
    }

    @Test
    fun `a locked phone keeps it to itself`() = test {
        locked = true
        come(1)
        assertEquals("Your Mac sent something", title)
        assertNull(up?.extras?.get(Notification.EXTRA_PICTURE))
        locked = false
        board.redraw()
        assertEquals("note 1", title)
        assertEquals("Your Mac sent something", up?.publicVersion?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString())
    }
}
