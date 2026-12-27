package dev.nyx.android.terminal

import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.unit.IntSize
import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalSession
import java.lang.reflect.Proxy
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** What is above the screen, as it is read from a Mac that is away now and then, or that knows some of it only later. */
@OptIn(ExperimentalCoroutinesApi::class)
class HistoryTest {
    private val status = MutableStateFlow<TermStatus>(TermStatus.Live)
    private var pictures = emptyList<TermPicture>()
    private val asked = mutableListOf<Pair<Long, Int>>()

    private inner class Session(others: TerminalSession) : TerminalSession by others {
        override val status = this@HistoryTest.status
        override suspend fun history(before: Long, count: Int): TermHistory? {
            asked += before to count
            if (status.value != TermStatus.Live) return null
            val first = maxOf(before - count, 0)
            return TermHistory(first, (first until before).map(::line), pictures.map { it.copy(row = (it.row - first).toInt()) })
        }
    }

    private fun line(number: Long) = TermLine(listOf(TermRun("$number")))

    private fun screen(top: Long) = TermScreen(80, 10, (top until top + 10).map(::line), historySize = top.toInt(), top = top)

    private fun terminal(top: Long): TerminalState {
        val none = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(TerminalSession::class.java)) { _, method, _ -> error(method.name) } as TerminalSession
        return TerminalState(Session(none), screen(top)).apply {
            grid = Grid(10f, 20f, 0f, 0f)
            size = IntSize(800, 200)
        }
    }

    private fun TestScope.pass(ms: Long = 100) {
        repeat((ms / 50).toInt()) {
            Snapshot.sendApplyNotifications()
            advanceTimeBy(50)
            runCurrent()
        }
    }

    @Test
    fun `what was looked for while the Mac was away is read when it is back`() = runTest {
        val terminal = terminal(top = 1_000)
        status.value = TermStatus.ReadOnly(null)
        backgroundScope.launch { terminal.readHistory() }
        terminal.scrollBy(4_000f)
        pass(10_000)
        assertNull(terminal.line(805))
        assertEquals("it is not asked over and over", 1, asked.size)
        status.value = TermStatus.Live
        pass(3_000)
        assertEquals(line(805), terminal.line(805))
    }

    @Test
    fun `a picture that the Mac was still decoding as its line left is there soon after`() = runTest {
        val terminal = terminal(top = 0)
        backgroundScope.launch { terminal.readHistory() }
        backgroundScope.launch { terminal.readLatePictures() }
        pass()
        terminal.show(screen(top = 300))
        pass(1_000)
        assertNotNull(terminal.line(5))
        terminal.scrollBy(5_900f)
        pass(1_000)
        assertEquals(emptyList<String>(), terminal.pictures.near.map { it.placed.id })
        pictures = listOf(TermPicture("late", 3, 0, 4, 10, 100, 50))
        pass(5_000)
        assertEquals(listOf("late"), terminal.pictures.near.map { it.placed.id })
        val times = asked.size
        pass(30_000)
        assertEquals("once is enough", times, asked.size)
    }

    @Test
    fun `a selection is all of its text, or nothing when the Mac cannot be asked for the rest`() = runTest {
        val terminal = terminal(top = 1_000)
        terminal.selectAll()
        status.value = TermStatus.ReadOnly(null)
        assertNull(terminal.selectedText())
        status.value = TermStatus.Live
        assertEquals((0L until 1_010).joinToString("\n"), terminal.selectedText())
        status.value = TermStatus.ReadOnly(null)
        terminal.selection = Selection(Spot(1_002, 0), Spot(1_003, 4))
        assertEquals("what is on the screen is here already", "1002\n1003", terminal.selectedText())
    }
}
