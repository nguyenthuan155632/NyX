package dev.nyx.android.terminal.pictures

import androidx.compose.ui.unit.IntSize
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen
import dev.nyx.android.terminal.Grid
import dev.nyx.android.terminal.TerminalState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class InlaidPicturesTest {
    private val lines = List(40) { TermLine(listOf(TermRun("line $it"))) }
    private val screen = TermScreen(80, 40, lines, historySize = 1_000, top = 1_000, pictures = List(100) { TermPicture("p$it", it / 12, it % 12 * 6, 1, 5, 64, 64) })

    private fun terminal(height: Int) = TerminalState(null, screen).apply {
        grid = Grid(10f, 20f, 0f, 0f)
        size = IntSize(800, height)
    }

    /** How often [value] is another object in a hundred frames. Once is fine: the first one is not always kept. */
    private fun TerminalState.timesMade(move: (Int) -> Float, value: () -> Any): Int {
        var last = value()
        return (0 until 100).count { frame ->
            scrollBy(move(frame))
            val before = last
            last = value()
            last !== before
        }
    }

    @Test
    fun `nothing is put together anew for each frame in which the text only moves`() {
        val terminal = terminal(height = 600)
        assertEquals(100, terminal.pictures.near.size)
        assertTrue(terminal.timesMade({ 3f }) { terminal.pictures.near } <= 1)
        assertTrue(terminal.timesMade({ -3f }) { terminal.pictures.leftOut } <= 1)
    }

    @Test
    fun `what a screen reader is told changes when a line comes into view, and not while it moves`() {
        val terminal = terminal(height = 210)
        terminal.scrollBy(425f)
        val within = { frame: Int -> if (frame % 2 == 0) 1f else -1f }
        assertTrue(terminal.timesMade(within) { terminal.visibleText } <= 1)
        assertTrue(terminal.timesMade(within) { terminal.pictures.inView } <= 1)
        val text = terminal.visibleText
        terminal.scrollBy(-100f)
        assertNotEquals(text, terminal.visibleText)
        val view = terminal.viewport!!.visible
        assertEquals(terminal.pictures.near.filter { it.first in view }.map { it.placed.id }, terminal.pictures.inView.map { it.id })
    }
}
