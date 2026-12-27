package dev.nyx.android.pair

import org.junit.Assert.assertEquals
import org.junit.Test

class DotsTest {
    @Test
    fun `the bright dot runs from the phone to the Mac`() {
        fun row(head: Float) = List(4) { dotAlpha(it, head) }
        assertEquals("as in the design", listOf(1f, 0.7f, 0.45f, 0.25f), row(0f))
        assertEquals(listOf(0.25f, 1f, 0.7f, 0.45f), row(1f))
        assertEquals(row(0f), row(4f))
    }
}
