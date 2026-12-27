package dev.nyx.android.terminal

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import dev.nyx.android.link.TermCursor
import dev.nyx.android.link.fake.SampleTerminal
import org.junit.Assert.assertEquals
import org.junit.Test

/** A pane that keeps the size it has on the Mac: 100 columns of 10 pixels, on a view of 400. */
class SidewaysTest {
    private val sample = SampleTerminal.screen(SampleTerminal.shell).copy(cols = 100)

    private fun terminal(keepsSize: Boolean = true, cursor: Int = 0) = TerminalState(null).apply {
        size = IntSize(400, 600)
        grid = Grid(10f, 20f, 10f, 10f)
        this.keepsSize = keepsSize
        show(sample.copy(cursor = TermCursor(row = 0, col = cursor)))
    }

    private val TerminalState.pan get() = checkNotNull(viewport).pan

    @Test
    fun `a finger moves the long lines as far as they go`() {
        val terminal = terminal()
        assertEquals(-100f, terminal.panBy(-100f))
        assertEquals(100f, terminal.pan)
        assertEquals(-520f, terminal.panBy(-900f))
        assertEquals(620f, terminal.pan)
        assertEquals("nothing is left to move", 0f, terminal.panBy(-10f))
    }

    @Test
    fun `a pane that fits the phone does not move`() {
        assertEquals(0f, terminal(keepsSize = false).panBy(-100f))
    }

    @Test
    fun `the view goes with the cursor until a finger moves it, and again after typing`() {
        val terminal = terminal(cursor = 99)
        assertEquals(620f, terminal.pan)
        terminal.panBy(620f)
        terminal.show(sample.copy(cursor = TermCursor(row = 0, col = 90)))
        assertEquals(0f, terminal.pan)
        terminal.toBottom()
        assertEquals(570f, terminal.pan)
    }

    @Test
    fun `after a long line the start of the next is in view, not half a letter of it`() {
        val terminal = terminal(cursor = 99)
        terminal.show(sample.copy(cursor = TermCursor(row = 0, col = 2)))
        assertEquals(0f, terminal.pan)
        terminal.show(sample.copy(cursor = TermCursor(row = 0, col = 99)))
        terminal.show(sample.copy(cursor = TermCursor(row = 0, col = 45)))
        assertEquals("as much before the cursor as fits", 120f, terminal.pan)
        terminal.grid = Grid(7.3f, 20f, 10f, 10f)
        terminal.toBottom()
        assertEquals("a whole number of columns", 0f, (terminal.pan / 7.3f + 0.001f) % 1f, 0.01f)
    }

    @Test
    fun `the cursor comes into view again when the text or the keyboard changes the room`() {
        val terminal = terminal(cursor = 60)
        assertEquals("with four columns after it", 270f, terminal.pan)
        terminal.size = IntSize(300, 600)
        assertEquals(370f, terminal.pan)
        terminal.grid = Grid(5f, 10f, 10f, 10f)
        assertEquals("all columns up to the cursor are in view", 185f, terminal.pan)
    }

    @Test
    fun `smaller text that fits has nothing to move, and larger text keeps the columns in view`() {
        val terminal = terminal()
        terminal.panBy(-100f)
        terminal.grid = Grid(20f, 40f, 10f, 10f)
        assertEquals(200f, terminal.pan)
        assertEquals(1420f, terminal.beyond)
        terminal.grid = Grid(3f, 6f, 10f, 10f)
        assertEquals(0f, terminal.pan)
        assertEquals(0f, terminal.beyond)
    }

    @Test
    fun `a touch means the column that is under it`() {
        val terminal = terminal()
        terminal.panBy(-100f)
        assertEquals(10, terminal.spotAt(Offset(12f, 15f))?.col)
    }
}
