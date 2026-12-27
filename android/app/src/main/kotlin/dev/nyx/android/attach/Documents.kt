package dev.nyx.android.attach

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import dev.nyx.android.R
import dev.nyx.android.link.Upload
import dev.nyx.android.words.ResourceWords
import dev.nyx.android.words.fileSize
import java.io.IOException
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.ensureActive

/** What another app says of one of its files. Either may be missing, or wrong. */
internal class Facts(val name: String?, val size: Long?)

internal fun Context.facts(uri: Uri): Facts = try {
    contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
        fun <T> of(column: String, read: (Int) -> T): T? = it.getColumnIndex(column).takeIf { at -> at >= 0 && !it.isNull(at) }?.let(read)
        if (it.moveToFirst()) Facts(of(OpenableColumns.DISPLAY_NAME, it::getString)?.let(::readable), of(OpenableColumns.SIZE, it::getLong)) else null
    }
} catch (_: RuntimeException) {
    // Whatever the app that has the file throws.
    null
} ?: Facts(null, null)

/** A [name] without what turns the order of its letters: with that a program can end in "exe.png". */
internal fun readable(name: String): String =
    name.filterNot { it.isISOControl() || (it.category == CharCategory.FORMAT && it !in JOINERS) }

/** Of these emoji are made, and words in some scripts. */
private const val JOINERS = "\u200C\u200D"

/**
 * A copy of the file behind [uri], made piece by piece, so that a large one needs no room in memory. It is needed because
 * the right to read the original may end before the Mac is there. [most] is what the Mac takes, or null for no files.
 */
internal suspend fun copy(context: Context, uri: Uri, files: PictureFiles, most: Int?): Prepared {
    var name: String? = null
    fun unfit(text: Int, cause: Throwable? = null) = Unfit(context.getString(text), cause, name)
    files.clean()
    if (most == null) throw unfit(R.string.attach_no_files)
    if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw unfit(R.string.attach_file_unreadable)
    val facts = context.facts(uri)
    name = facts.name?.substringAfterLast('/')?.trim()?.ifEmpty { null }
    fun tooLarge() =
        Unfit(context.getString(R.string.attach_file_too_large, fileSize(most.toLong(), ResourceWords(context.resources))), name = name)
    if ((facts.size ?: 0) > most) throw tooLarge()
    val made = files.prepared()
    var whole = false
    try {
        val input = context.contentResolver.openInputStream(uri) ?: throw IOException("there is nothing behind it")
        input.use {
            made.outputStream().use { output ->
                val piece = ByteArray(PIECE)
                var size = 0L
                while (true) {
                    coroutineContext.ensureActive()
                    val read = input.read(piece)
                    if (read < 0) break
                    size += read
                    // What the other app said of the size need not be so.
                    if (size > most) throw tooLarge()
                    output.write(piece, 0, read)
                }
                // The Mac takes none of these.
                if (size == 0L) throw unfit(R.string.attach_file_empty)
            }
        }
        whole = true
    } catch (e: IOException) {
        throw unfit(R.string.attach_file_unreadable, e)
    } catch (e: SecurityException) {
        throw unfit(R.string.attach_file_gone, e)
    } catch (e: kotlin.coroutines.cancellation.CancellationException) {
        throw e
    } catch (e: RuntimeException) {
        throw unfit(R.string.attach_file_unreadable, e)
    } finally {
        if (!whole) made.delete()
    }
    val mime = try {
        context.contentResolver.getType(uri).orEmpty()
    } catch (_: RuntimeException) {
        ""
    }
    return Prepared(made, mime, name ?: context.getString(R.string.attach_file), thumb = null, Upload.Kind.Document)
}

private const val PIECE = 64 * 1024
