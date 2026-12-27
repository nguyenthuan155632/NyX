package dev.nyx.android.terminal.pictures

import dev.nyx.android.link.TermClip
import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermLeftOut
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermScreen
import dev.nyx.android.terminal.Scrollback
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlacedTest {
    private fun picture(id: String, row: Int, rows: Int = 4, col: Int = 0, z: Int = 0, clip: TermClip? = null) =
        TermPicture(id, row, col, rows, 10, 100, 50, z = z, clip = clip)

    private fun screen(top: Long, vararg pictures: TermPicture) =
        TermScreen(80, 10, List(10) { TermLine() }, historySize = top.toInt(), top = top, pictures = pictures.toList())

    private fun history(first: Long, count: Int, vararg pictures: TermPicture) = TermHistory(first, List(count) { TermLine() }, pictures.toList())

    private fun Scrollback.all(lines: LongRange) = inlaidIn(lines, ::pictures).map { Triple(it.placed.id, it.first, it.last) }

    @Test
    fun `rows count from the first line, and only lines that came along show a picture`() {
        val lines = slices(listOf(picture("a", -2), picture("b", 3, clip = TermClip(4, 0, 1, 3))), first = 100, count = 5)
        assertEquals(setOf(100L, 101L, 104L), lines.keys)
        assertEquals(98L, lines.getValue(100).single().placed.box.line)
        assertEquals(Cells(104, 0, 1, 3), lines.getValue(104).single().placed.shown)
    }

    @Test
    fun `the parts of a picture on two pages are one`() {
        val scrollback = Scrollback()
        scrollback.add(200, 50, history(150, 50, picture("a", 48)))
        scrollback.add(250, 50, history(200, 50, picture("a", -2), picture("b", 10)))
        assertEquals(listOf(Triple("a", 198L, 201L), Triple("b", 210L, 213L)), scrollback.all(150L..249L))
    }

    @Test
    fun `lines that are read again have what they show now`() {
        val scrollback = Scrollback()
        scrollback.add(200, 50, history(150, 50, picture("a", 10)))
        scrollback.add(200, 50, history(150, 50))
        assertTrue(scrollback.all(150L..199L).isEmpty())
        assertTrue(!scrollback.hasPictures)
    }

    @Test
    fun `what leaves the screen keeps its pictures until the history has them`() {
        val scrollback = Scrollback()
        scrollback.moved(screen(0, picture("a", 1), picture("low", 8, rows = 6)), screen(3, picture("a", -2)))
        assertEquals("the first lines of it left", listOf(Triple("a", 1L, 2L)), scrollback.all(0L..2L))
        scrollback.add(3, 3, history(0, 3, picture("a", 1)))
        assertEquals(listOf(Triple("a", 1L, 2L)), scrollback.all(0L..2L))
        assertEquals(setOf("a"), scrollback.pictureIds)
        assertTrue("they start anew", scrollback.moved(screen(3), screen(0)))
        assertTrue(scrollback.pictureIds.isEmpty())
    }

    @Test
    fun `pictures go with the lines that the Mac drops`() {
        val scrollback = Scrollback()
        scrollback.add(50, 50, history(0, 50, picture("a", 1), picture("b", 40)))
        scrollback.moved(screen(50), screen(60).copy(historySize = 30))
        assertEquals(setOf("b"), scrollback.pictureIds)
    }

    @Test
    fun `they are drawn in their order, the higher ones last`() {
        val lines = slices(listOf(picture("over", 0, z = 2), picture("late", 0, rows = 9), picture("early", 1), picture("under", 3, z = -1)), 0, 10)
        assertEquals(listOf("under", "late", "early", "over"), inlaidIn(0L..9L) { lines[it].orEmpty() }.map { it.placed.id })
    }

    @Test
    fun `the cell of those that were left out stays with its line`() {
        val scrollback = Scrollback()
        scrollback.add(50, 20, history(30, 20).copy(picturesLeftOut = TermLeftOut(7, 4, 2)))
        assertEquals(LeftOut(7, 34, 2), scrollback.leftOut(34))
        scrollback.add(50, 20, history(30, 20))
        assertNull(scrollback.leftOut(34))
    }
}
