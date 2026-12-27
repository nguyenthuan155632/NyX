package dev.nyx.android.attach

import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.MatrixCursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import androidx.core.net.toUri
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.Limits
import dev.nyx.android.link.Upload
import dev.nyx.android.settings.PictureSize
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PreparerTest {
    private val context = ApplicationProvider.getApplicationContext<Application>()
    private var size = PictureSize.Large
    private val files = PictureFiles(context)
    private var limits = Limits(file = 100_000)
    private val preparer = Preparer(context, files, { size }, { limits })

    /** Another app, with one file. */
    class Gallery : ContentProvider() {
        override fun onCreate() = true
        override fun query(uri: Uri, columns: Array<String>?, where: String?, values: Array<String>?, order: String?) =
            MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf(NAME)) }
        override fun getType(uri: Uri) = "image/*"
        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            opened()
            return if (uri.lastPathSegment == "secret") throw SecurityException() else ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        }
        override fun insert(uri: Uri, values: ContentValues?) = null
        override fun delete(uri: Uri, where: String?, values: Array<String>?) = 0
        override fun update(uri: Uri, new: ContentValues?, where: String?, values: Array<String>?) = 0
    }

    @Before
    fun gallery() {
        Robolectric.buildContentProvider(Gallery::class.java).create("gallery")
    }

    private fun prepare(bytes: ByteArray): Prepared {
        file.writeBytes(bytes)
        return runBlocking { preparer.prepare("content://gallery/1".toUri()) }
    }

    private fun failure(uri: String): String? =
        assertThrows(Unfit::class.java) { runBlocking { preparer.prepare(uri.toUri()) } }.message

    /** Red on the left, blue on the right. */
    private fun halves(width: Int, height: Int) = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also {
        val canvas = Canvas(it)
        canvas.drawColor(Color.BLUE)
        canvas.drawRect(0f, 0f, width / 2f, height.toFloat(), Paint().apply { color = Color.RED })
    }

    private fun Bitmap.file(format: Bitmap.CompressFormat) = ByteArrayOutputStream().also { compress(format, 95, it) }.toByteArray()

    /** As a camera writes it: held upright, with a note of where that was. */
    private fun turned(jpeg: ByteArray): ByteArray {
        val note = "SECRET PLACE\u0000\u0000".toByteArray()
        val tiff = byteArrayOf(0x4D, 0x4D, 0, 42, 0, 0, 0, 8, 0, 2) +
            byteArrayOf(0x01, 0x0E, 0, 2, 0, 0, 0, note.size.toByte(), 0, 0, 0, 38) +
            byteArrayOf(0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0) + byteArrayOf(0, 0, 0, 0) + note
        val body = "Exif\u0000\u0000".toByteArray() + tiff
        return jpeg.copyOfRange(0, 2) + byteArrayOf(-1, 0xE1.toByte(), 0, (body.size + 2).toByte()) + body + jpeg.copyOfRange(2, jpeg.size)
    }

    private fun Prepared.open() = BitmapFactory.decodeFile(file.path)

    private fun ByteArray.has(text: String) = String(this, Charsets.ISO_8859_1).contains(text)

    @Test
    fun `a photo is turned upright, made smaller, and says nothing of where it was taken`() {
        val photo = turned(halves(4000, 3000).file(Bitmap.CompressFormat.JPEG))
        assertTrue(photo.has("SECRET PLACE"))
        val made = prepare(photo)
        val picture = made.open()
        assertEquals("image/jpeg", made.mime)
        assertEquals(1920 to 2560, picture.width to picture.height)
        // The left side of the sensor is at the top now.
        assertTrue(Color.red(picture.getPixel(960, 100)) > 200)
        assertTrue(Color.blue(picture.getPixel(960, 2460)) > 200)
        val bytes = made.file.readBytes()
        assertFalse(bytes.has("SECRET") || bytes.has("Exif"))
        assertEquals(240 to 320, made.thumb!!.width to made.thumb.height)
        assertEquals("holiday", made.name)
    }

    @Test
    fun `an old phone turns it as well`() {
        val photo = turned(halves(400, 300).file(Bitmap.CompressFormat.JPEG))
        val picture = decodeInSteps(photo, 200).bitmap
        assertEquals(150 to 200, picture.width to picture.height)
        assertTrue(Color.red(picture.getPixel(75, 10)) > 200)
        assertTrue(Color.blue(picture.getPixel(75, 190)) > 200)
    }

    @Test
    fun `a screenshot stays a PNG, and anything else becomes a JPEG`() {
        val screenshot = prepare(halves(1080, 2400).file(Bitmap.CompressFormat.PNG))
        assertEquals("image/png", screenshot.mime)
        assertEquals(1080, screenshot.open().width)
        assertEquals("image/jpeg", prepare(halves(300, 200).file(Bitmap.CompressFormat.WEBP_LOSSLESS)).mime)
    }

    @Test
    fun `the setting says how large it is at most`() {
        val photo = halves(4000, 1000).file(Bitmap.CompressFormat.JPEG)
        size = PictureSize.Medium
        assertEquals(1600, prepare(photo).open().width)
        size = PictureSize.Original
        assertEquals(4000, prepare(photo).open().width)
    }

    @Test
    fun `a PNG that is large becomes a JPEG, without black where it was transparent`() {
        val noise = Random(1)
        val picture = Bitmap.createBitmap(IntArray(600 * 600) { if (it < 600 * 100) 0 else noise.nextInt() or (0xFF shl 24) }, 600, 600, Bitmap.Config.ARGB_8888)
        val made = encode(picture, wasPng = true, aim = 700_000)!!
        assertEquals("image/jpeg", made.mime)
        val opened = BitmapFactory.decodeByteArray(made.bytes, 0, made.bytes.size)
        assertTrue(Color.red(opened.getPixel(300, 40)) > 240)
        // Smaller again and again, and then not at all.
        val small = encode(picture, wasPng = false, aim = 60_000, most = 90_000)!!
        assertTrue(small.bytes.size <= 90_000)
        assertNull(encode(picture, wasPng = false, aim = 10, most = 10))
    }

    @Test
    fun `what cannot be read says why`() {
        file.writeText("a text")
        assertEquals("This is not a picture the phone can read.", failure("content://gallery/1"))
        assertEquals("The other app no longer lets NyX read this picture. Pick it again.", failure("content://gallery/secret"))
        assertEquals("This is not a picture the phone can read.", failure("file:///data/data/dev.nyx.android/secret"))
    }

    private fun document(uri: String = "content://gallery/1") = runBlocking { preparer.document(uri.toUri()).read() }

    private fun left() = java.io.File(context.cacheDir, "attach/ready").listFiles().orEmpty().size

    @Test
    fun `a document goes byte for byte, also when it is a picture`() {
        val photo = turned(halves(400, 300).file(Bitmap.CompressFormat.JPEG))
        file.writeBytes(photo)
        val made = document()
        assertTrue(photo.contentEquals(made.file.readBytes()))
        assertEquals("holiday.jpg", made.name)
        assertEquals(Upload.Kind.Document, made.kind)
        assertNull(made.thumb)
    }

    @Test
    fun `a document that cannot go says why, and leaves nothing behind`() {
        fun why(uri: String = "content://gallery/1") = assertThrows(Unfit::class.java) { document(uri) }.message
        val before = left()
        file.writeBytes(ByteArray(100_001))
        assertEquals("This file is too large: the Mac takes up to 98 KB.", why())
        assertEquals("The other app no longer lets NyX read this file. Pick it again.", why("content://gallery/secret"))
        assertEquals("The phone can’t read this file, or has no room for a copy of it.", why("file:///data/data/dev.nyx.android/secret"))
        limits = Limits()
        assertEquals("NyX on the Mac takes only pictures from a phone. Update it there to send other files.", why())
        assertEquals(before, left())
    }

    @Test
    fun `an empty file is not taken to the Mac`() {
        val before = left()
        file.writeBytes(ByteArray(0))
        assertEquals("This file is empty: there is nothing to send.", assertThrows(Unfit::class.java) { document() }.message)
        assertEquals(before, left())
    }

    @Test
    fun `a name cannot be made to read as another`() {
        assertEquals("xgnp.exe", readable("x\u202Egnp.exe"))
        assertEquals("a b.txt", readable("a b\n\u0007.txt"))
        assertEquals("\uD83D\uDC68\u200D\uD83D\uDC69.png", readable("\uD83D\uDC68\u200D\uD83D\uDC69.png"))
    }

    @Test
    fun `what was taken away while it was read leaves nothing behind`() {
        val before = left()
        file.writeBytes(halves(40, 30).file(Bitmap.CompressFormat.JPEG))
        val uri = "content://gallery/1".toUri()
        val threads = Executors.newFixedThreadPool(4)
        val preparer = Preparer(context, files, { size }, { limits }, threads.asCoroutineDispatcher())
        // Often: it may be read before or after somebody waits for it.
        for (source in (1..40).flatMap { listOf(preparer.source(uri), preparer.document(uri)) }) {
            runBlocking {
                // The job is over before it can say what it made.
                val job = launch { source.read() }
                opened = { job.cancel() }
                job.join()
                opened = {}
                assertTrue(job.isCancelled)
            }
        }
        // Nobody waited for them, so some may still be reading.
        threads.shutdown()
        assertTrue(threads.awaitTermination(10, TimeUnit.SECONDS))
        assertEquals(before, left())
    }

    @Test
    fun `an app that never gives its picture holds back no other once it is taken away`() {
        val picture = halves(40, 40).file(Bitmap.CompressFormat.PNG)
        file.writeBytes(picture)
        val stuck = CountDownLatch(1)
        val asked = CountDownLatch(1)
        opened = { asked.countDown(); stuck.await() }
        try {
            runBlocking {
                val first = launch(Dispatchers.Default) { preparer.prepare("content://gallery/1".toUri()) }
                assertTrue(asked.await(5, TimeUnit.SECONDS))
                opened = {}
                first.cancel()
                assertEquals("image/png", withTimeout(5_000) { preparer.prepare("content://gallery/2".toUri()) }.mime)
            }
        } finally {
            stuck.countDown()
        }
    }

    @Test
    fun `what was on its way when the app was ended goes as it starts`() {
        val old = files.prepared().apply { writeText("old") }
        old.setLastModified(System.currentTimeMillis() - 5_000)
        val started = System.currentTimeMillis() - 1_000
        val new = files.prepared().apply { writeText("new") }
        files.leftOver(started)
        assertFalse(old.exists())
        assertTrue(new.exists())
    }

    @Test
    fun `files are gone after a day`() {
        val old = files.prepared().apply { writeText("old") }
        val new = files.prepared().apply { writeText("new") }
        old.setLastModified(System.currentTimeMillis() - PictureFiles.KEPT_MS - 1_000)
        files.clean()
        assertFalse(old.exists())
        assertTrue(new.exists())
    }

    @Test
    fun `a name is one the user knows`() {
        assertEquals("sketch.v2", plainName("sketch.v2.png", "Photo"))
        for (name in listOf(null, "1000012345.jpg", "0b8c2a4e-1111-4222-8333-0123456789ab.jpg")) assertEquals("Photo", plainName(name, "Photo"))
    }

    private companion object {
        const val NAME = "holiday.jpg"

        /** What happens as the app is asked for its file. */
        var opened: () -> Unit = {}
        val file: File = File.createTempFile("gallery", null).apply { deleteOnExit() }
    }
}
