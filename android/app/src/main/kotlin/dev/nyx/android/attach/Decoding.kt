@file:SuppressLint("ExifInterface")

package dev.nyx.android.attach

import android.annotation.SuppressLint
import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import androidx.annotation.RequiresApi
import dev.nyx.android.agent.pictures.sampleFor
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer
import kotlin.math.roundToInt

/** A picture the right way up, no longer than asked for. [mime] is what its file was. */
internal class Decoded(val bitmap: Bitmap, val mime: String)

/** The most that is read. The picture itself may be larger than what the Mac takes, as it is made smaller here. */
private const val MOST_READ = 100 * 1024 * 1024

/** Reads what the phone can read. Anything else is an [IOException], and a file beyond all measure an [OutOfMemoryError]. */
internal fun ContentResolver.decode(uri: Uri, most: Int): Decoded {
    val length = openAssetFileDescriptor(uri, "r")?.use { it.length } ?: throw IOException("nothing to read")
    if (length > MOST_READ) throw OutOfMemoryError("$length bytes")
    val bytes = openInputStream(uri)?.use(::readAll) ?: throw IOException("nothing to read")
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) decodeWhole(bytes, most) else decodeInSteps(bytes, most)
}

/** What the other app said of the length need not be so, and it may have said nothing. */
private fun readAll(input: InputStream): ByteArray {
    val all = ByteArrayOutputStream()
    val piece = ByteArray(64 * 1024)
    while (true) {
        val read = input.read(piece)
        if (read < 0) return all.toByteArray()
        if (all.size() + read > MOST_READ) throw OutOfMemoryError("more than $MOST_READ bytes")
        all.write(piece, 0, read)
    }
}

/** The decoder turns the picture by itself. It knows HEIC, and AVIF from Android 12 on. */
@RequiresApi(Build.VERSION_CODES.P)
private fun decodeWhole(bytes: ByteArray, most: Int): Decoded {
    var mime = ""
    val bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
        mime = info.mimeType
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
        val (width, height) = fitted(info.size.width, info.size.height, most)
        if (width != info.size.width || height != info.size.height) decoder.setTargetSize(width, height)
    }
    // Else a picture with more than the usual brightness takes that along, with metadata of its own.
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) bitmap.gainmap = null
    return Decoded(bitmap, mime)
}

/** For Android 8, which has neither the decoder nor HEIC. */
internal fun decodeInSteps(bytes: ByteArray, most: Int): Decoded {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    if (options.outWidth <= 0 || options.outHeight <= 0) throw IOException("no picture")
    options.inSampleSize = sampleFor(options.outWidth, options.outHeight, most)
    options.inJustDecodeBounds = false
    val raw = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: throw IOException("no picture")
    val turn = if (options.outMimeType == "image/jpeg") turnOf(bytes.inputStream()) else Matrix()
    val (width, height) = fitted(raw.width, raw.height, most)
    turn.preScale(width.toFloat() / raw.width, height.toFloat() / raw.height)
    return Decoded(Bitmap.createBitmap(raw, 0, 0, raw.width, raw.height, turn, true), options.outMimeType.orEmpty())
}

/** How a camera says that it was held. The class of the system is enough to read this one number. */
private fun turnOf(file: InputStream): Matrix = Matrix().apply {
    when (ExifInterface(file).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
        ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> postScale(-1f, 1f)
        ExifInterface.ORIENTATION_ROTATE_180 -> postRotate(180f)
        ExifInterface.ORIENTATION_FLIP_VERTICAL -> postScale(1f, -1f)
        ExifInterface.ORIENTATION_TRANSPOSE -> {
            postRotate(90f)
            postScale(-1f, 1f)
        }
        ExifInterface.ORIENTATION_ROTATE_90 -> postRotate(90f)
        ExifInterface.ORIENTATION_TRANSVERSE -> {
            postRotate(270f)
            postScale(-1f, 1f)
        }
        ExifInterface.ORIENTATION_ROTATE_270 -> postRotate(270f)
    }
}

/** The size with at most [most] pixels on the longest side. Nothing is made larger. */
internal fun fitted(width: Int, height: Int, most: Int): Pair<Int, Int> {
    val longest = maxOf(width, height)
    if (longest <= most) return width to height
    fun part(side: Int) = (side.toLong() * most / longest.toDouble()).roundToInt().coerceAtLeast(1)
    return part(width) to part(height)
}
