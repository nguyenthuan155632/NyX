package dev.nyx.android.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class GridTest {
    private val grid = Grid(cellWidth = 10f, cellHeight = 20f, sidePadding = 14f, topPadding = 12f)

    private fun view(scroll: Float = 0f, used: Int = 5, history: Int = 100, height: Int = 212) =
        Viewport(grid, height, top = 1_000, historySize = history, used = used, scroll = scroll)

    @Test
    fun `the columns and rows that fit`() {
        assertEquals(Fit(cols = 38, rows = 10), grid.fit(412, 212))
        assertEquals("a hidden view still has a size", Fit(2, 1), grid.fit(0, 0))
    }

    @Test
    fun `a full screen lower than the view stands at the bottom, below its history`() {
        val full = view().copy(full = true)
        assertEquals("the last line ends at the bottom", 212f, full.y(1_005))
        assertEquals(994L..1_004L, full.visible)
        assertEquals("the oldest line can come to the top", 12f, full.copy(scroll = full.maxScroll).y(900))
        assertEquals("all of a short history shows from the top", 12f, view(history = 2).copy(full = true).y(998))
        assertEquals("a cleared screen begins at the top", 12f, view().y(1_000))
    }

    @Test
    fun `larger text has fewer cells`() {
        fun fit(size: Float) = Grid(size * 0.6f, TextSizes.lineHeight(size).toFloat(), 14f, 12f).fit(412, 602)
        assertEquals(Fit(51, 31), fit(12.5f))
        assertEquals(Fit(47, 28), fit(13.5f))
    }

    @Test
    fun `a pinch moves in half steps within limits`() {
        assertEquals(13.5f, TextSizes.pinched(12.5f, 1.08f))
        assertEquals(12.5f, TextSizes.pinched(12.5f, 1.01f))
        assertEquals(20f, TextSizes.pinched(12.5f, 9f))
        assertEquals(9f, TextSizes.pinched(12.5f, 0.1f))
        assertEquals(7f, TextSizes.pinched(12.5f, 0.1f, smallest = 7f))
    }

    @Test
    fun `the lines have the height of the design`() {
        assertEquals(listOf(19, 21), listOf(12.5f, 13.5f).map(TextSizes::lineHeight))
    }

    @Test
    fun `a short screen starts at the top, a tall one shows its end`() {
        assertEquals(12f, view().y(1_000))
        assertEquals(212f - 20f, view(used = 30).y(1_029))
    }

    @Test
    fun `lines are found where they are drawn`() {
        val view = view(scroll = 57f)
        for (line in 990L..1_004L) assertEquals(line, view.lineAt(view.y(line) + 1))
    }

    @Test
    fun `scrolled all the way, the oldest line stands at the top`() {
        val view = view().let { it.copy(scroll = it.maxScroll) }
        assertEquals(12f, view.y(view.oldest))
        assertEquals(900L, view.visible.first)
    }

    @Test
    fun `without a history there is nothing to scroll`() {
        assertEquals(0f, view(history = 0).maxScroll)
    }

    @Test
    fun `at the bottom the view follows the output`() {
        assertEquals(0f, follow(0f, 1_000, 1_007, 20f, hold = false))
    }

    @Test
    fun `further up the text stays where it is`() {
        val scroll = follow(50f, 1_000, 1_003, 20f, hold = false)
        assertEquals(110f, scroll)
        val before = view(scroll = 50f)
        val after = before.copy(top = 1_003, scroll = scroll, historySize = 103)
        assertEquals(before.y(995), after.y(995))
    }

    @Test
    fun `a selection holds the view at the bottom too`() {
        assertEquals(40f, follow(0f, 1_000, 1_002, 20f, hold = true))
    }

    @Test
    fun `a swipe has to go far or fast`() {
        assertEquals(1, swipeTo(-200f, 0f, far = 150f, fast = 1_000f))
        assertEquals(-1, swipeTo(60f, 2_000f, far = 150f, fast = 1_000f))
        assertNull(swipeTo(60f, 100f, far = 150f, fast = 1_000f))
        assertNull("flung back", swipeTo(60f, -2_000f, far = 150f, fast = 1_000f))
    }
}
