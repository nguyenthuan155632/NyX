package dev.nyx.android.link.fake

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import androidx.core.graphics.createBitmap
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import java.io.ByteArrayOutputStream

/** Draws the pictures of the sample: a page in a browser, or a screen of a phone when it is higher than wide. */
object FakePictures {
    private const val PAPER = 0xFFFAFAF7.toInt()
    private const val INK = 0xFF31404F.toInt()
    private const val SOFT = 0xFFD9DEE2.toInt()
    private val Accents = intArrayOf(0xFF3E7C74.toInt(), 0xFF5B6FA8.toInt(), 0xFFB0713B.toInt(), 0xFF8A5A83.toInt())

    fun read(ref: PictureRef, maxSide: Int): PictureData {
        val out = ByteArrayOutputStream()
        draw(ref, maxSide).compress(Bitmap.CompressFormat.PNG, 100, out)
        return PictureData(out.toByteArray(), "image/png")
    }

    fun draw(ref: PictureRef, maxSide: Int): Bitmap {
        val width = ref.width ?: 1600
        val height = ref.height ?: 1000
        val scale = minOf(1f, maxSide.toFloat() / maxOf(width, height))
        val bitmap = createBitmap((width * scale).toInt().coerceAtLeast(1), (height * scale).toInt().coerceAtLeast(1))
        val canvas = Canvas(bitmap)
        canvas.scale(scale, scale)
        val accent = Accents[Math.floorMod(ref.id.hashCode(), Accents.size)]
        Pen(canvas).run { if (height > width) phone(width.toFloat(), height.toFloat(), accent) else page(width.toFloat(), height.toFloat(), accent) }
        return bitmap
    }

    private class Pen(private val canvas: Canvas) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

        fun box(x: Float, y: Float, width: Float, height: Float, color: Int, radius: Float = 0f) {
            paint.color = color
            canvas.drawRoundRect(x, y, x + width, y + height, radius, radius, paint)
        }

        fun words(text: String, x: Float, y: Float, size: Float, color: Int = INK) {
            paint.color = color
            paint.textSize = size
            canvas.drawText(text, x, y, paint)
        }

        /** Lines of text, too small to read. */
        fun lines(x: Float, y: Float, width: Float, count: Int, height: Float) = repeat(count) { line ->
            box(x, y + line * height * 2.2f, width * if (line == count - 1) 0.6f else 1f, height, SOFT, height / 2)
        }

        fun page(width: Float, height: Float, accent: Int) {
            box(0f, 0f, width, height, PAPER)
            box(0f, 0f, width, 84f, SOFT)
            repeat(3) { box(28f + it * 38f, 30f, 24f, 24f, Color.WHITE, 12f) }
            box(180f, 20f, width - 360f, 44f, Color.WHITE, 22f)
            words("localhost:3000", 210f, 51f, 26f)
            box(0f, 84f, width, 330f, accent)
            words("A small shop", 110f, 240f, 76f, Color.WHITE)
            box(110f, 290f, 230f, 66f, Color.WHITE, 33f)
            words("Sign in", 170f, 335f, 32f, accent)
            repeat(3) { card ->
                val x = 110f + card * (width - 220f + 40f) / 3
                box(x, 480f, (width - 300f) / 3, 200f, if (card == 1) accent else SOFT, 18f)
                lines(x, 720f, (width - 300f) / 3, 3, 20f)
            }
        }

        fun phone(width: Float, height: Float, accent: Int) {
            box(0f, 0f, width, height, PAPER)
            words("9:41", 70f, 90f, 42f)
            box(width / 2 - 70f, height * 0.16f, 140f, 140f, accent, 40f)
            words("Welcome back", 110f, height * 0.33f, 84f)
            lines(110f, height * 0.36f, width - 330f, 2, 26f)
            for (field in listOf("Email", "Password").withIndex()) {
                val y = height * (0.45f + 0.1f * field.index)
                box(110f, y, width - 220f, 150f, Color.WHITE, 30f)
                words(field.value, 160f, y + 92f, 44f, 0xFF7A8792.toInt())
            }
            box(110f, height * 0.67f, width - 220f, 160f, accent, 80f)
            words("Sign in", width / 2 - 75f, height * 0.67f + 98f, 48f, Color.WHITE)
            box(width / 2 - 180f, height - 50f, 360f, 14f, INK, 7f)
        }
    }
}
