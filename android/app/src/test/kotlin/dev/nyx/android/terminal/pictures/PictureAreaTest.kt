package dev.nyx.android.terminal.pictures

import dev.nyx.android.terminal.Grid
import dev.nyx.android.terminal.Viewport
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PictureAreaTest {
    private val area = PictureArea()
    private val grid = Grid(cellWidth = 10f, cellHeight = 20f, sidePadding = 14f, topPadding = 12f)

    private fun view(scroll: Float = 0f, pan: Float = 0f, grid: Grid = this.grid) =
        Viewport(grid, height = 612, top = 1_000, historySize = 100, used = 30, scroll = scroll, pan = pan)

    private fun picture(
        line: Long = 1_002, col: Int = 3, rows: Int = 8, cols: Int = 24, width: Int = 960, height: Int = 640,
        fill: Boolean = false, clip: Cells? = null,
    ) = Placed("a", Cells(line, col, rows, cols), width, height, 0, fill, clip)

    private fun find(placed: Placed, view: Viewport = view(), width: Int = 400, cols: Int = 120): Boolean =
        area.find(Inlaid(placed, placed.shown.line, placed.shown.line + placed.shown.rows - 1), view, width, cols)

    private val place get() = listOf(area.left, area.top, area.right, area.bottom)

    @Test
    fun `it keeps its shape in the middle of its box`() {
        // The box is 240 by 160 at 44, 52, just as the picture is.
        assertTrue(find(picture()))
        assertEquals(listOf(44f, 52f, 284f, 212f), place)
        assertFalse(area.isCut)
        find(picture(width = 400, height = 640))
        assertEquals("as high as the box", listOf(114f, 52f, 214f, 212f), place)
        find(picture(width = 960, height = 320))
        assertEquals("as wide as the box", listOf(44f, 92f, 284f, 172f), place)
        find(picture(width = 960, height = 320, fill = true))
        assertEquals(listOf(44f, 52f, 284f, 212f), place)
        find(picture(width = 12, height = 8))
        assertEquals("a small one is made larger", listOf(44f, 52f, 284f, 212f), place)
    }

    @Test
    fun `it grows and shrinks with the text`() {
        find(picture(), view(grid = Grid(20f, 40f, 14f, 12f)).copy(used = 12))
        assertEquals(listOf(74f, 92f, 554f, 412f), place)
        // All 120 columns of the Mac on a phone: cells of three pixels.
        find(picture(), view(grid = Grid(3.1f, 6f, 14f, 12f)))
        assertEquals(listOf(25f, 24f, 97f, 72f), place)
    }

    @Test
    fun `it moves with the text`() {
        find(picture(), view(scroll = 57.4f))
        assertEquals(52f + 57, area.top)
        assertTrue("above the screen, in the history", find(picture(line = 960), view(scroll = 900f)))
        assertEquals(12f - 40 * 20 + 900, area.top)
        assertFalse("not there yet", find(picture(line = 960)))
        assertFalse("gone below", find(picture(), view(scroll = 700f)))
    }

    @Test
    fun `sideways only what is left of the edge counts`() {
        assertTrue(find(picture(col = 40), view(pan = 100f)))
        assertFalse(find(picture(col = 40)))
        assertFalse(find(picture(col = 3), view(pan = 290f)))
        assertTrue(find(picture(col = 3), view(pan = 280f)))
    }

    @Test
    fun `it is cut to its clip, to the lines that are known and to the last column`() {
        assertTrue(find(picture(clip = Cells(1_004, 5, 2, 4))))
        assertEquals("the picture stays as large as it is", listOf(44f, 52f, 284f, 212f), place)
        assertEquals(listOf(64f, 92f, 104f, 132f), listOf(area.fromX, area.fromY, area.toX, area.toY))
        assertTrue(area.isCut)
        assertTrue(area.has(70f, 100f))
        assertFalse(area.has(50f, 100f))

        assertTrue(area.find(Inlaid(picture(line = 998), 1_000, 1_005), view(), 400, 120))
        assertEquals(12f, area.fromY)
        assertEquals("begins above", 12f - 40, area.top)

        assertTrue(find(picture(), cols = 10))
        assertEquals(114f, area.toX)
        assertFalse("nothing of a narrow one is in the clip", find(picture(width = 80, height = 640, clip = Cells(1_002, 3, 8, 2))))
    }

    @Test
    fun `it is asked for as large as it shows, and never larger than it is`() {
        val picture = picture()
        find(picture)
        assertEquals("240 pixels, in steps", 256, area.side(picture))
        find(picture, view(grid = Grid(100f, 200f, 14f, 12f)))
        assertEquals(960, area.side(picture))
        val small = picture(width = 100, height = 50)
        find(small)
        assertEquals(100, area.side(small))
        val huge = picture(width = 9_000, height = 6_000)
        find(huge, view(grid = Grid(400f, 800f, 14f, 12f)))
        assertEquals(2048, area.side(huge))
        // Pulled to a wide box, a square one needs as many pixels as that is wide.
        val square = picture(width = 1_000, height = 1_000, fill = true)
        find(square)
        assertEquals(256, area.side(square))
    }
}
