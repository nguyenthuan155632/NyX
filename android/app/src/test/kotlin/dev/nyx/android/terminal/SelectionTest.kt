package dev.nyx.android.terminal

import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermRun
import dev.nyx.android.terminal.Selection.Handle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SelectionTest {
    private fun line(text: String, wrapped: Boolean = false) = ReadLine(TermLine(listOf(TermRun(text))).pieces(), wrapped)

    private fun copy(selection: Selection, vararg lines: ReadLine) = selection.text { lines.getOrNull(it.toInt()) }

    @Test
    fun `characters stand on their cells`() {
        val pieces = TermLine(listOf(TermRun("ab✓c"), TermRun("日本", wide = true), TermRun("é"))).pieces()
        assertEquals(listOf("ab" to 0, "✓" to 2, "c" to 3, "日" to 4, "本" to 6, "é" to 8), pieces.map { it.text to it.col })
        assertEquals(9, pieces.usedCells())
        assertEquals("✓c日", pieces.text(2, 6))
        assertEquals("half of a wide character is all of it", "本", pieces.text(7, 8))
    }

    @Test
    fun `an accent of its own shares the cell of its letter`() {
        val pieces = TermLine(listOf(TermRun("e\u0301x"))).pieces()
        assertEquals(listOf("e\u0301" to 0, "x" to 1), pieces.map { it.text to it.col })
    }

    @Test
    fun `blanks at the end are not used`() {
        assertEquals(2, line("ab   ").pieces.usedCells())
        assertEquals(0, line("   ").pieces.usedCells())
    }

    @Test
    fun `a word takes paths and options with it`() {
        fun word(text: String, col: Int): String {
            val pieces = line(text).pieces
            val found = wordAt(Spot(0, col), pieces)
            return pieces.text(found.start.col, found.end.col)
        }
        assertEquals("src/auth/timeout.ts", word("at src/auth/timeout.ts:48", 8))
        assertEquals("--stat", word("git diff --stat", 10))
        assertEquals("(", word("f (x)", 2))
        assertEquals("tiếng", word("nói tiếng Việt", 5))
    }

    @Test
    fun `the first and last line are cut, the ones between are whole`() {
        val selection = Selection(Spot(0, 2), Spot(2, 3))
        assertEquals("cdef\nmiddle\nxyz", copy(selection, line("abcdef  "), line("middle   "), line("xyzw")))
    }

    @Test
    fun `wrapped lines are copied as one`() {
        val selection = Selection(Spot(0, 0), Spot(2, 4))
        assertEquals("a long line\nnext", copy(selection, line("a long ", wrapped = true), line("line"), line("next")))
    }

    @Test
    fun `the columns that are painted`() {
        val selection = Selection(Spot(5, 3), Spot(7, 29))
        assertEquals(3..27, selection.columns(5, cells = 28))
        assertEquals("an empty line shows one cell", 0..0, selection.columns(6, cells = 0))
        assertEquals(0..28, selection.columns(7, cells = 29))
        assertEquals("not beyond the text", 0..9, selection.columns(7, cells = 10))
        assertNull(selection.columns(8, cells = 10))
    }

    @Test
    fun `an end moves with its handle`() {
        val selection = Selection(Spot(1, 4), Spot(1, 8))
        assertEquals(Selection(Spot(1, 4), Spot(2, 3)), selection.moved(Handle.End, Spot(2, 2)))
        assertEquals(Selection(Spot(0, 1), Spot(1, 8)), selection.moved(Handle.Start, Spot(0, 1)))
    }

    @Test
    fun `an end stops at the other and keeps a cell`() {
        val selection = Selection(Spot(1, 4), Spot(1, 8))
        assertEquals(Selection(Spot(1, 4), Spot(1, 5)), selection.moved(Handle.End, Spot(1, 1)))
        assertEquals(Selection(Spot(1, 7), Spot(1, 8)), selection.moved(Handle.Start, Spot(1, 9)))
    }

    @Test
    fun `dragging selects whole words both ways`() {
        val anchor = Selection(Spot(3, 4), Spot(3, 8))
        assertEquals(Selection(Spot(2, 0), Spot(3, 8)), wordsBetween(anchor, Selection(Spot(2, 0), Spot(2, 3))))
        assertEquals(Selection(Spot(3, 4), Spot(4, 9)), wordsBetween(anchor, Selection(Spot(4, 5), Spot(4, 9))))
    }
}
