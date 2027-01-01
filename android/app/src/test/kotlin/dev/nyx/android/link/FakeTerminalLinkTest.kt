package dev.nyx.android.link

import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeTerminalLink
import dev.nyx.android.link.fake.term
import dev.nyx.android.link.fake.wrap
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class FakeTerminalLinkTest {
    private class Setup(scope: TestScope) {
        val link = FakeLink(scope.backgroundScope, now = { 1_800_000_000 }).also { it.show(FakeLink.Scene.NothingWaiting) }
        val terminals = FakeTerminalLink(scope.backgroundScope, link, link::change, now = { 1_800_000_000 })
    }

    private fun TestScope.open(pane: Long, setup: Setup = Setup(this)): Pair<TerminalSession, FakeLink> {
        val session = setup.terminals.open(pane)
        assertEquals(TermStatus.Opening, session.status.value)
        advanceTimeBy(600)
        assertEquals(TermStatus.Live, session.status.value)
        return session to setup.link
    }

    private val TerminalSession.lastLine get() = screen.value!!.lines.last().text()

    private fun TermLine.text() = runs.joinToString("") { it.text }

    @Test
    fun `typing shows after the prompt and runs with Return`() = runTest {
        val (shell, _) = open(13)
        shell.type("lx")
        shell.key(TermKey.Backspace)
        shell.type("s")
        assertEquals("❯ ls", shell.lastLine)
        shell.key(TermKey.Enter)
        assertEquals("❯ ", shell.lastLine)
        assertTrue(shell.screen.value!!.lines.any { it.text().startsWith("docs") })
    }

    @Test
    fun `the numbers of the lines stay right while the server prints`() = runTest {
        val (server, _) = open(12)
        val first = server.screen.value!!
        assertTrue(first.historySize > 0)
        val above = server.history(first.top, 3)!!
        assertEquals(3, above.lines.size)
        advanceTimeBy(5_000)
        val later = server.screen.value!!
        assertTrue(later.top > first.top)
        assertEquals(above, server.history(first.top, 3))
    }

    @Test
    fun `ctrl C stops the server`() = runTest {
        val (server, link) = open(12)
        server.key(TermKey.character("c"), ctrl = true)
        assertEquals("❯ ", server.lastLine)
        val pane = link.workspace.value!!.windows.first().tabs.first().panes.find { it.id == 12L }
        assertEquals(Pane.State.Idle, pane?.state)
    }

    @Test
    fun `what runs is only closed by force`() = runTest {
        val (server, link) = open(12)
        val asked = server.closePane(force = false) as CloseAnswer.Running
        assertEquals("pnpm dev", asked.command)
        val again = server.closePane(force = true, "something else") as CloseAnswer.Running
        assertEquals(asked, again)
        assertEquals(CloseAnswer.Closed, server.closePane(force = true))
        advanceTimeBy(100)
        assertEquals(TermStatus.Closed, server.status.value)
        assertEquals(
            Layout.Split(true, 0.5f, Layout.Leaf(11), Layout.Leaf(13)),
            link.workspace.value!!.windows.first().tabs.first().layout,
        )
    }

    @Test
    fun `without the link nothing is typed`() = runTest {
        val (shell, link) = open(13)
        link.show(FakeLink.Scene.Reconnecting)
        advanceTimeBy(100)
        assertEquals(TermStatus.ReadOnly(1_800_000_000), shell.status.value)
        shell.type("x")
        assertEquals("❯ ", shell.lastLine)
        assertEquals(CloseAnswer.Unreachable, shell.closePane(force = true))
    }

    @Test
    fun `a shell that failed takes no more keys and can be closed`() = runTest {
        val (shell, _) = open(13)
        shell.type("exit 127")
        shell.key(TermKey.Enter)
        assertEquals(TermStatus.Failed("The shell stopped with code 127."), shell.status.value)
        val last = shell.lastLine
        shell.type("x")
        assertEquals(last, shell.lastLine)
        assertEquals(CloseAnswer.Closed, shell.closePane(force = false))
    }

    @Test
    fun `long lines wrap and say so`() {
        val rows = term("{g:abc}defgh").wrap(3)
        assertEquals(listOf("abc", "def", "gh"), rows.map { it.text() })
        assertEquals(listOf(true, true, false), rows.map { it.wrapped })
    }

    @Test
    fun `screens and answers survive JSON`() {
        val screen = TermScreen(
            cols = 80,
            rows = 24,
            lines = listOf(
                TermLine(listOf(TermRun("a", TermColor.Ansi(3), TermColor.Rgb(0x102030), bold = true)), wrapped = true),
            ),
            cursor = TermCursor(1, 2, TermCursor.Shape.Bar),
            historySize = 7,
            top = 1_007,
        )
        assertEquals(screen, Json.decodeFromString<TermScreen>(Json.encodeToString(screen)))
        val statuses = listOf(TermStatus.Live, TermStatus.ReadOnly(5), TermStatus.Failed("no"))
        assertEquals(statuses, Json.decodeFromString<List<TermStatus>>(Json.encodeToString(statuses)))
        assertEquals("\"Enter\"", Json.encodeToString(TermKey.Enter))
    }
}
