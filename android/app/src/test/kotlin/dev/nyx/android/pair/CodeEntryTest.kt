package dev.nyx.android.pair

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CodeEntryTest {
    /** Does to [CodeEntry] what a keyboard does: changes the field at its selection. */
    private fun CodeEntry.type(characters: String): CodeEntry = characters.fold(this) { entry, character ->
        val field = entry.toFieldValue()
        val typed = field.text.replaceRange(field.selection.min, field.selection.max, character.toString())
        entry.edit(typed, field.selection.min + 1)
    }

    private fun CodeEntry.backspace(): CodeEntry {
        val field = toFieldValue()
        val from = if (field.selection.collapsed) (field.selection.min - 1).coerceAtLeast(0) else field.selection.min
        return edit(field.text.removeRange(from, field.selection.max), from)
    }

    @Test
    fun `a tap between two boxes means the nearest`() {
        // Boxes of 100 with 20 between them.
        val width = 6 * 100 + 5 * 20
        assertEquals(listOf(0, 0, 1, 1, 5), listOf(-3f, 108f, 118f, 130f, 720f).map { boxAt(it, width) })
    }

    @Test
    fun `typing moves on to the next box`() {
        var entry = CodeEntry()
        assertEquals(0, entry.activeBox)
        entry = entry.type("k")
        assertEquals("K" to 1, entry.text to entry.activeBox)
        entry = entry.type("7m")
        assertEquals("K7M" to 3, entry.text to entry.activeBox)
        assertFalse(entry.isComplete)
    }

    @Test
    fun `the sixth character completes the code and more is ignored`() {
        val entry = CodeEntry().type("k7m4pq")
        assertTrue(entry.isComplete)
        assertNull(entry.activeBox)
        assertEquals("K7M4PQ", entry.type("z").text)
    }

    @Test
    fun `backspace empties the box before and moves back`() {
        var entry = CodeEntry().type("K7M4PQ").backspace()
        assertEquals("K7M4P" to 5, entry.text to entry.activeBox)
        entry = entry.backspace().backspace()
        assertEquals("K7M" to 3, entry.text to entry.activeBox)
        repeat(5) { entry = entry.backspace() }
        assertEquals("" to 0, entry.text to entry.activeBox)
    }

    @Test
    fun `only letters and digits count, in upper case`() {
        assertEquals("AB1", CodeEntry().type("a-b 1é_").text)
        val before = CodeEntry().type("K7")
        assertEquals(before, before.type(" "))
    }

    @Test
    fun `a pasted code fills every box, whatever was there`() {
        assertEquals("K7M4PQ", CodeEntry().paste("k7m4pq").text)
        assertEquals("K7M4PQ", CodeEntry().paste(" K7M-4PQ\n").text)
        assertEquals("K7M4PQ", CodeEntry().type("abc").paste("K7M4PQ").text)
        assertEquals("K7M4PQ", CodeEntry().type("abcdef").choose(2).paste("K7M4PQ").text)
    }

    @Test
    fun `a shorter paste goes in at the cursor`() {
        val entry = CodeEntry().type("K7").paste("m4")
        assertEquals("K7M4" to 4, entry.text to entry.activeBox)
        assertEquals(entry, entry.paste("--"))
    }

    @Test
    fun `a chosen box is overwritten, then the next one`() {
        var entry = CodeEntry().type("AAAAAA").choose(2)
        assertEquals(2, entry.activeBox)
        entry = entry.type("b")
        assertEquals("AABAAA" to 3, entry.text to entry.activeBox)
        assertEquals("AABCAA", entry.type("c").text)
    }

    @Test
    fun `backspace in the middle keeps going back`() {
        var entry = CodeEntry().type("ABCDEF").choose(3).backspace()
        assertEquals("ABCEF" to 3, entry.text to entry.activeBox)
        entry = entry.backspace()
        assertEquals("ABEF" to 2, entry.text to entry.activeBox)
        assertEquals("ABXEF", entry.type("x").text)
    }

    @Test
    fun `an empty box further on leads to the first empty one`() {
        assertEquals(2, CodeEntry().type("K7").choose(5).activeBox)
    }
}
