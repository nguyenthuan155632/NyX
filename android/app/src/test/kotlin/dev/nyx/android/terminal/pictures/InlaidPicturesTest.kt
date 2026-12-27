package dev.nyx.android.terminal.pictures

import androidx.compose.ui.unit.IntSize
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen
import dev.nyx.android.terminal.Grid
import dev.nyx.android.terminal.TerminalState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class InlaidPicturesTest {
    private val lines = List(40) { TermLine(listOf(TermRun("line $it"))) }
    private val screen = TermScreen(80, 40, lines, historySize = 1_000, top = 1_000, pictures = List(100) { TermPicture("p$it", it / 12, it % 12 * 6, 1, 5, 64, 64) })

    @Test
    fun `nothing is put together anew for a frame in which the text only moves`() {
        val terminal = TerminalState(null, screen).apply {
            grid = Grid(10f, 20f, 0f, 0f)
            size = IntSize(800, 600)
        }
        val (near, leftOut) = terminal.pictures.near to terminal.pictures.leftOut
        assertEquals(100, near.size)
        repeat(100) {
            terminal.scrollBy(3f)
            assertSame(near, terminal.pictures.near)
            assertSame(leftOut, terminal.pictures.leftOut)
        }
    }
}
