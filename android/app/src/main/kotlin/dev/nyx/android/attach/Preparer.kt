package dev.nyx.android.attach

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.scale
import dev.nyx.android.R
import dev.nyx.android.link.Limits
import dev.nyx.android.link.Upload
import dev.nyx.android.settings.PictureSize
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

/** A picture or another file as the Mac takes it, in a file of its own. */
class Prepared(val file: File, val mime: String, val name: String, val thumb: ImageBitmap?, val kind: Upload.Kind = Upload.Kind.Picture)

/** This cannot be sent, and trying once more changes nothing. The message is a sentence for the user. */
class Unfit(
    message: String,
    cause: Throwable? = null,
    /** Of the file, as far as it is known. */
    val name: String? = null,
) : Exception(message, cause)

/** What gives a picture or another file, off the main thread. */
fun interface Source {
    suspend fun read(): Prepared

    /** Known before it is read. */
    val kind: Upload.Kind get() = Upload.Kind.Picture
}

/**
 * Makes a file for the Mac of whatever the user picked, beside the main thread. A picture is made anew, and anything else
 * is a copy, byte for byte. [limits] says how much the Mac takes.
 */
class Preparer(
    private val context: Context,
    private val files: PictureFiles,
    private val size: () -> PictureSize,
    private val limits: () -> Limits = { Limits() },
    private val work: CoroutineDispatcher = Dispatchers.IO,
) {
    /** A large photo takes a hundred megabytes while it is open. */
    private val turns = Semaphore(1)

    /** [after] is called once [uri] was read, or could not be. */
    fun source(uri: Uri, after: () -> Unit = {}) = Source {
        try {
            prepare(uri)
        } finally {
            after()
            files.drop(uri, context)
        }
    }

    /** The file behind [uri] as it is. */
    fun document(uri: Uri): Source = object : Source {
        override val kind get() = Upload.Kind.Document
        override suspend fun read() = making { copy(context, uri, files, limits().file) }
    }

    /**
     * Beside the main thread. What was made for something that was taken away meanwhile goes at once. Nobody waits for it
     * then: the other app may never give the rest, and that must not hold back the next one.
     */
    private suspend fun making(make: suspend () -> Prepared): Prepared {
        val unwanted = AtomicBoolean()
        val made = AtomicReference<Prepared>()
        fun clear() {
            if (unwanted.get()) made.get()?.file?.delete()
        }
        val reading = CoroutineScope(work).async { make().also { made.set(it); clear() } }
        try {
            // What is there already is given even to who was taken away.
            return reading.await().also { currentCoroutineContext().ensureActive() }
        } catch (e: CancellationException) {
            unwanted.set(true)
            reading.cancel()
            clear()
            throw e
        }
    }

    suspend fun prepare(uri: Uri): Prepared = turns.withPermit {
        making {
            files.clean()
            if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw Unfit(context.getString(R.string.attach_no_picture))
            try {
                make(uri)
            } catch (e: OutOfMemoryError) {
                throw Unfit(context.getString(R.string.attach_too_large), e)
            } catch (e: IOException) {
                throw Unfit(context.getString(R.string.attach_no_picture), e)
            } catch (e: SecurityException) {
                // The app it came from has taken it back.
                throw Unfit(context.getString(R.string.attach_gone), e)
            } catch (e: RuntimeException) {
                // Whatever that app throws comes through to here.
                throw Unfit(context.getString(R.string.attach_no_picture), e)
            }
        }
    }

    private fun make(uri: Uri): Prepared {
        val size = size()
        val decoded = context.contentResolver.decode(uri, size.longest)
        val most = limits().picture
        val aim = if (size == PictureSize.Original) most else minOf(AIM, most)
        val encoded = encode(decoded.bitmap, wasPng = decoded.mime == "image/png", aim, most)
            ?: throw Unfit(context.getString(R.string.attach_too_large))
        val (width, height) = fitted(decoded.bitmap.width, decoded.bitmap.height, THUMB)
        val thumb = decoded.bitmap.scale(width, height).asImageBitmap()
        val name = nameOf(uri)
        val file = files.prepared()
        try {
            file.writeBytes(encoded.bytes)
        } catch (e: IOException) {
            file.delete()
            throw e
        }
        return Prepared(file, encoded.mime, name, thumb)
    }

    private fun nameOf(uri: Uri) = plainName(context.facts(uri).name, context.getString(R.string.attach_photo))

    private companion object {
        /** What a picture should have at most. The Mac takes more. */
        const val AIM = 3 * 1024 * 1024

        /** The longest side of a small one, in pixels. */
        const val THUMB = 320
    }
}

/** Without its ending. A name that is only a number, or none of the user's, says nothing. */
internal fun plainName(name: String?, otherwise: String): String =
    name?.substringBeforeLast('.')?.trim()?.take(64)?.takeIf { given -> given.any(Char::isLetter) && !Given.matches(given) } ?: otherwise

/** As this app calls a photo of the camera. */
private val Given = Regex("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}")
