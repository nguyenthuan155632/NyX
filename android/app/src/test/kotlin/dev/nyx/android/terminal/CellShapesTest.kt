package dev.nyx.android.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CellShapesTest {
    @Test
    fun `frames have arms to the cells they meet`() {
        assertEquals(CellShape.Arms(up = 0, right = 1, down = 1, left = 0), cellShape("┌"))
        assertEquals(CellShape.Arms(up = 1, right = 0, down = 0, left = 1, round = true), cellShape("╯"))
    }

    @Test
    fun `blocks fill from below and from the left`() {
        assertEquals(CellShape.Blocks(listOf(CellShape.Part(0f, 0f, 1f, 1f))), cellShape("█"))
        assertEquals(CellShape.Blocks(listOf(CellShape.Part(0f, 0.75f, 1f, 1f))), cellShape("▂"))
        assertEquals(CellShape.Blocks(listOf(CellShape.Part(0f, 0f, 0.125f, 1f))), cellShape("▏"))
        assertEquals(CellShape.Blocks(listOf(CellShape.Part(0f, 0f, 0.875f, 1f))), cellShape("▉"))
    }

    @Test
    fun `letters come from the font`() {
        assertNull(cellShape("a"))
        assertNull(cellShape("✓"))
        assertNull(cellShape(""))
    }
}
