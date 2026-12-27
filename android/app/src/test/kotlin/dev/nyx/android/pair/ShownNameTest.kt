package dev.nyx.android.pair

import org.junit.Assert.assertEquals
import org.junit.Test

class ShownNameTest {
    @Test
    fun `a name cannot turn the text around it`() = assertEquals("Mac of moc", shownName(" Mac\u202e of\u200b moc\n"))
}
