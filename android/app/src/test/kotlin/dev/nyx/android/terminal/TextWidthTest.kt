package dev.nyx.android.terminal

import dev.nyx.android.settings.PaneText
import dev.nyx.android.settings.PaneText.Mode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TextWidthTest {
    @Test
    fun `all columns fit, and one more would not`() {
        // A cell is 0.6 of the size: 100 columns on 600 pixels have 10.
        assertEquals(10f, fittingSize(100, 600f, 0.6f, 12.5f), 0.001f)
        val size = fittingSize(97, 611f, 0.6f, 12.5f)
        assertTrue(97 * 0.6f * size <= 611f)
        assertTrue(97 * 0.6f * (size + 0.06f) > 611f)
    }

    @Test
    fun `it stops at the smallest size that can be read, and never grows past the usual one`() {
        assertEquals(FLOOR_SIZE, fittingSize(180, 360f, 0.6f, 12.5f))
        assertEquals(12.5f, fittingSize(20, 600f, 0.6f, 12.5f))
        assertEquals("nothing is known yet", 12.5f, fittingSize(0, 0f, 0.6f, 12.5f))
    }

    @Test
    fun `the size is counted in the letters of the phone`() {
        assertEquals(8f, fittingSize(100, 960f, 0.6f, 12.5f) { it / 2 }, 0.001f)
    }

    @Test
    fun `how the phone is held decides until the person does`() {
        assertEquals(Mode.Fit, widthOf(null, landscape = true).mode)
        assertEquals(Mode.Readable, widthOf(null, landscape = false).mode)
        assertEquals(Mode.Readable, widthOf(PaneText(Mode.Readable), landscape = true).mode)
    }

    @Test
    fun `the button goes between the two, and from a free size to the whole width`() {
        assertEquals(PaneText(Mode.Readable), PaneText(Mode.Fit).other())
        assertEquals(PaneText(Mode.Fit), PaneText(Mode.Readable).other())
        assertEquals(PaneText(Mode.Fit), PaneText(Mode.Free, 9f).other())
        assertEquals(9f, PaneText(Mode.Free, 9f).sizeWith(readable = 12.5f, fitting = 7f))
    }

    @Test
    fun `two quick taps count, and one of them or a pinch does not`() {
        val taps = TwoFingerTaps()
        assertFalse(taps.ended(1_000, 1_080, still = true))
        assertTrue(taps.ended(1_200, 1_280, still = true))
        assertFalse("the third begins anew", taps.ended(1_400, 1_480, still = true))
        assertFalse("too late", taps.ended(3_000, 3_080, still = true))
        assertFalse(taps.ended(3_200, 3_280, still = false))
        assertFalse(taps.ended(3_400, 3_480, still = true))
    }
}
