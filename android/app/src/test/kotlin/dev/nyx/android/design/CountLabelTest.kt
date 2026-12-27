package dev.nyx.android.design

import org.junit.Assert.assertEquals
import org.junit.Test

class CountLabelTest {
    @Test
    fun `a badge has room for two digits`() = assertEquals(listOf("1", "99", "99+", "99+"), listOf(1, 99, 100, 500).map(::countLabel))
}
