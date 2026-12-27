package dev.nyx.android.attach

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputContentInfo
import android.content.ClipDescription
import androidx.core.net.toUri
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.pair.incomingPairLink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Pictures that come from other apps. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class SharedTest {
    private val one = "content://gallery/1".toUri()

    private fun share(uri: Uri, type: String = "image/png") =
        Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)

    @Test
    fun `shared pictures are taken`() {
        assertEquals(listOf(one), pictures(share(one)))
        assertNull(incomingPairLink(share(one).putExtra(Intent.EXTRA_TEXT, "from the web")))
        val several = Intent(Intent.ACTION_SEND_MULTIPLE).setType("image/*")
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, arrayListOf(one, "content://gallery/2".toUri()))
        assertEquals(2, pictures(several)?.size)
        assertEquals(emptyList<Uri>(), pictures(share("file:///data/data/dev.nyx.android/files/pairing".toUri())))
        assertNull("a text may be a link", pictures(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "nyx://pair?")))
        assertNull(pictures(share(one).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)))
        assertNull(pictures(null))
    }

    @Test
    fun `any other file is taken as it is`() {
        val clip = "content://gallery/clip.mp4".toUri()
        val hidden = "content://gallery/hidden".toUri()
        val mixed = Intent(Intent.ACTION_SEND_MULTIPLE).setType("*/*")
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, arrayListOf(clip, one, hidden))
        assertEquals(listOf(Incoming(clip, false), Incoming(one, true), Incoming(hidden, false)), shared(mixed))
        assertEquals(listOf(Incoming(one, false)), shared(share(one, "application/pdf")))
        assertEquals("no phone reads it as a picture", listOf(Incoming(one, false)), shared(share(one, "image/svg+xml")))
        val notes = share(one, "text/plain").putExtra(Intent.EXTRA_TEXT, "nyx://pair?h=a")
        assertEquals(listOf(Incoming(one, false)), shared(notes))
        assertNull("a file with a text is no link", incomingPairLink(notes))
    }

    private fun pictures(intent: Intent?) = shared(intent)?.onEach { assertTrue(it.isPicture) }?.map { it.uri }

    private fun shared(intent: Intent?) = incomingFiles(intent) { uri ->
        when {
            uri == one -> "image/png"
            "mp4" in uri.path.orEmpty() -> "video/mp4"
            else -> null
        }
    }

    @Test
    fun `agents come first, and only one picture goes into a terminal`() {
        val workspace = SampleWorkspace.quiet(1_800_000_000L)
        val places = placesFor(workspace, 1, agents = true)
        assertTrue(places.first().isAgent && places.any { !it.isAgent })
        assertTrue(placesFor(workspace, 2, agents = true).all { it.isAgent })
        assertTrue(placesFor(workspace, 2, agents = false).isEmpty())
        assertTrue(placesFor(null, 1, agents = true).isEmpty())
    }

    @Test
    fun `the keyboard is told that pictures are taken, and gives them`() {
        val taken = mutableListOf<Uri>()
        val info = EditorInfo()
        val view = View(ApplicationProvider.getApplicationContext())
        val connection = BaseInputConnection(view, true).takingPictures(info) { uri, letGo ->
            taken += uri
            letGo()
        }
        assertEquals(listOf("image/*"), info.contentMimeTypes!!.toList())
        fun content(type: String) = InputContentInfo(one, ClipDescription("", arrayOf(type)))
        assertTrue(connection.commitContent(content("image/gif"), 0, Bundle()))
        assertFalse(connection.commitContent(content("video/mp4"), 0, null))
        assertEquals(listOf(one), taken)
    }
}
