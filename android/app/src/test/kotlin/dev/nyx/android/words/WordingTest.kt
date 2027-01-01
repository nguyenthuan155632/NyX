package dev.nyx.android.words

import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleWorkspace
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L
private const val MINUTE = 60L
private const val HOUR = 60 * MINUTE

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class WordingTest {
    private val words = phoneWords()

    private fun status(kind: Kind, state: State, detail: String? = null, minutes: Long? = null) =
        paneStatus(Pane(1, "x", kind, state, detail, minutes?.let { NOW - it * MINUTE }), NOW, words)

    private fun workspace(vararg panes: Pane) = Workspace(
        listOf(Window(1, 1, listOf(Tab(1, "api", null, null, Layout.Leaf(1), panes.toList())))),
    )

    private fun pane(id: Long, kind: Kind, state: State, since: Long? = null) =
        Pane(id, "p$id", kind, state, since = since)

    @Test
    fun `the rows of the design read as designed`() {
        assertEquals("Needs an answer", status(Kind.Agent, State.Waiting, minutes = 2))
        assertEquals("Working, 6 min", status(Kind.Agent, State.Working, minutes = 6))
        assertEquals("pnpm dev, 42 min", status(Kind.Command, State.Running, "pnpm dev", 42))
        assertEquals("Idle", status(Kind.Shell, State.Idle))
        assertEquals("Finished, all passed", status(Kind.Command, State.Finished, "all passed", 5))
    }

    @Test
    fun `a dialog in the terminal is no question to answer`() =
        assertEquals("A dialog is open", paneStatus(Pane(1, "x", Kind.Agent, State.Waiting, hasDialog = true), NOW, words))

    @Test
    fun `a row leaves out what is not known`() {
        assertEquals("Working", status(Kind.Agent, State.Working))
        assertEquals("Working", status(Kind.Agent, State.Working, minutes = 0))
        assertEquals("Running, 1 min", status(Kind.Command, State.Running, minutes = 1))
        assertEquals("Finished", status(Kind.Agent, State.Finished, detail = " "))
        assertEquals("Failed", status(Kind.Command, State.Failed))
        assertEquals("Failed, exit code 1", status(Kind.Command, State.Failed, "exit code 1"))
        assertEquals("localhost:3000", status(Kind.Web, State.Idle, "localhost:3000"))
        assertEquals("Open", status(Kind.Editor, State.Idle))
    }

    @Test
    fun `time grows from minutes to days`() {
        assertNull(elapsed(NOW - 59, NOW, words))
        assertNull("a clock that runs ahead", elapsed(NOW + 30, NOW, words))
        assertEquals("1 min", elapsed(NOW - 60, NOW, words))
        assertEquals("59 min", elapsed(NOW - HOUR + 1, NOW, words))
        assertEquals("1 h", elapsed(NOW - HOUR, NOW, words))
        assertEquals("3 h 5 min", elapsed(NOW - 3 * HOUR - 5 * MINUTE, NOW, words))
        assertEquals("1 day", elapsed(NOW - 24 * HOUR, NOW, words))
        assertEquals("2 days", elapsed(NOW - 50 * HOUR, NOW, words))
    }

    @Test
    fun `the headline counts the agents that wait`() {
        assertEquals(Headline("One agent is waiting"), headline(SampleWorkspace.waiting(NOW), words))
        val two = workspace(pane(1, Kind.Agent, State.Waiting), pane(2, Kind.Agent, State.Waiting))
        assertEquals("Two agents are waiting", headline(two, words).title)
        val many = workspace(*Array(11) { pane(it.toLong(), Kind.Agent, State.Waiting) })
        assertEquals("11 agents are waiting", headline(many, words).title)
    }

    @Test
    fun `all quiet says what still runs`() {
        assertEquals(
            Headline("All quiet", "Two agents are working. You’ll hear when they need you."),
            headline(SampleWorkspace.quiet(NOW), words),
        )
        fun note(vararg panes: Pane) = headline(workspace(*panes), words).note
        assertEquals(
            "One agent is working. You’ll hear when it needs you.",
            note(pane(1, Kind.Agent, State.Working), pane(2, Kind.Command, State.Running)),
        )
        assertEquals("No agent is working. One command is running.", note(pane(1, Kind.Command, State.Running)))
        assertEquals(
            "No agent is working. Two commands are running.",
            note(pane(1, Kind.Command, State.Running), pane(2, Kind.Shell, State.Running)),
        )
        assertEquals("Nothing is running on your Mac.", note(pane(1, Kind.Shell, State.Idle)))
    }

    @Test
    fun `no tabs is not the same as quiet`() {
        assertEquals("No tabs open", headline(Workspace(emptyList()), words).title)
        assertEquals("Only editors are open", headline(Workspace(listOf(Window(1, 1, emptyList())), editors = setOf(5)), words).title)
    }

    @Test
    fun `whoever waits longest comes first`() {
        val waiting = workspace(
            pane(1, Kind.Agent, State.Waiting),
            pane(2, Kind.Agent, State.Waiting, NOW - 60),
            pane(3, Kind.Agent, State.Working, NOW - 900),
            pane(4, Kind.Agent, State.Waiting, NOW - 600),
        ).waitingPanes()
        assertEquals(listOf(4L, 2L, 1L), waiting.map { it.pane.id })
        assertEquals("p4 in api", waiting.first().title(words))
        assertEquals("It needs an answer from you", waiting.first().question(words))
    }

    @Test
    fun `tabs are counted`() {
        assertEquals("1 tab", tabCount(1, words))
        assertEquals("2 tabs", tabCount(2, words))
        assertEquals("1 tab", tabsIn(workspace().windows.single(), words))
        assertEquals("Only editors", tabsIn(Window(1, 1, emptyList()), words))
    }
}
