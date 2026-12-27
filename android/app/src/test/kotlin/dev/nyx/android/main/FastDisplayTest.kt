package dev.nyx.android.main

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FastDisplayTest {
    private fun mode(id: Int, rate: Float, width: Int = 1260) = DisplayRate(id, width, 2800, rate)

    @Test
    fun `the fastest mode is asked for`() {
        val modes = listOf(mode(1, 120f), mode(2, 144f), mode(3, 90f), mode(4, 60f))
        assertEquals(2, fastestMode(modes, now = modes[3])?.id)
    }

    @Test
    fun `the resolution stays`() {
        val modes = listOf(mode(1, 60f), mode(2, 90f), mode(3, 144f, width = 1080))
        assertEquals(2, fastestMode(modes, now = modes[0])?.id)
    }

    @Test
    fun `a display of one rate is left alone`() = assertNull(fastestMode(listOf(mode(1, 60f)), now = mode(1, 60f)))
}
