package dev.nyx.android.attach

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import dev.nyx.android.link.MOST_UPLOADED
import java.io.ByteArrayOutputStream

internal class Encoded(val bytes: ByteArray, val mime: String)

/** From good to just good enough. */
private val Qualities = listOf(85, 75, 65)

/** How often a picture is made smaller before it is given up. */
private const val TRIES = 4

/**
 * [picture] as a file of at most [aim] bytes, or a little more when that takes too much away. A bitmap has nothing but
 * its pixels, so neither has the file: no place, no camera, no time. A PNG stays one while it is small, as a
 * screenshot is: its letters stay sharp. Null when it is too large however small it is made.
 */
internal fun encode(picture: Bitmap, wasPng: Boolean, aim: Int, most: Int = MOST_UPLOADED): Encoded? {
    if (wasPng) picture.file(Bitmap.CompressFormat.PNG, 100).takeIf { it.size <= aim }?.let { return Encoded(it, "image/png") }
    var now = picture.onWhite()
    repeat(TRIES) {
        var last = ByteArray(0)
        for (quality in Qualities) {
            last = now.file(Bitmap.CompressFormat.JPEG, quality)
            if (last.size <= aim) return Encoded(last, "image/jpeg")
        }
        if (last.size <= most) return Encoded(last, "image/jpeg")
        val (width, height) = fitted(now.width, now.height, maxOf(now.width, now.height) * 7 / 10)
        now = now.scale(width.coerceAtLeast(1), height.coerceAtLeast(1))
    }
    return null
}

private fun Bitmap.file(format: Bitmap.CompressFormat, quality: Int): ByteArray =
    ByteArrayOutputStream().also { compress(format, quality, it) }.toByteArray()

/** A JPEG has no transparent parts, and would make them black. */
private fun Bitmap.onWhite(): Bitmap {
    if (!hasAlpha()) return this
    val whole = createBitmap(width, height)
    Canvas(whole).apply {
        drawColor(Color.WHITE)
        drawBitmap(this@onWhite, 0f, 0f, null)
    }
    return whole
}
