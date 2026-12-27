package dev.nyx.android.terminal

import android.content.Context
import android.graphics.Paint
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Density
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.TermRun
import dev.nyx.android.settings.TerminalFont
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class FallbackTest {
    /** Faces that have only these characters. */
    private fun fallback(vararg faces: String, signs: Int = 0) =
        Fallback(faces.size, signs) { face, text -> text.all { it in faces[face] } }

    @Test
    fun `the first font that has a character draws it`() {
        val fonts = fallback("a", "a✻", "✻")
        assertEquals(Drawn("a", 0), fonts.of("a"))
        assertEquals(Drawn("✻", 1), fonts.of("✻"))
    }

    @Test
    fun `the keys of a player are drawn as letters, unless a picture is asked for`() {
        val fonts = fallback("⏵⏵\uFE0F", "▶", signs = 1)
        assertEquals(Drawn("▶", 1), fonts.of("⏵"))
        assertEquals(Drawn("▶", 1), fonts.of("⏵\uFE0E"))
        assertEquals(Drawn("⏵\uFE0F", 0), fonts.of("⏵\uFE0F"))
    }

    @Test
    fun `a mark that a font does not know does not cost the sign`() {
        assertEquals(Drawn("✓", 0), fallback("✓").of("✓\uFE0E"))
    }

    @Test
    fun `what no font has is a sign like it, and a dot at last`() {
        assertEquals(Drawn("*", 0), fallback("*").of("✻"))
        assertEquals(Drawn("·", 0), fallback("·").of("\uE0B0"))
    }

    @Test
    fun `no cell shows a box, with any of the fonts`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val signs = "⏴⏵⏶⏷⏸⏹⏺⎿⎯✻✽✢✳✶❯➜✔✘◉◯⧉◐⚒↯\uE0B0\uF418".map(Char::toString) + "⏵\uFE0E"
        for (font in TerminalFont.entries) {
            val term = TermFont(context, font, 12f, Density(2f))
            for (sign in signs) {
                val drawn = term.drawn(sign)
                val paint = Paint(term.paint(TermRun(sign), Color.White, drawn.face))
                assertTrue("$sign as ${drawn.text} with $font", paint.hasGlyph(drawn.text))
            }
        }
    }
}
