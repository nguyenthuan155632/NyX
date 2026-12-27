package dev.nyx.android.design

import org.junit.Assert.assertEquals
import org.junit.Test

class CountWordsTest {
    @Test
    fun `both sides are said`() = assertEquals("+12" to "−4", countWords(12, 4))

    @Test
    fun `a side without lines is left out`() {
        assertEquals("+12" to null, countWords(12, 0))
        assertEquals(null to "−41", countWords(0, 41))
    }

    @Test
    fun `nothing is said of a file without lines`() {
        assertEquals(null to null, countWords(0, 0))
        assertEquals(null to null, countWords(null, null))
    }
}
