package dev.nyx.android.agent

import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.fake.FakeTabsLink
import dev.nyx.android.link.fake.changePane
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val CLAUDE = 11L
private const val CODEX = 21L
private const val NEW = 52L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class NewSessionsTest {
    private val said = mutableListOf<String>()
    private val arrived = mutableListOf<Arrival>()
    private val asked = mutableListOf<Long>()
    private val told = mutableListOf<Pair<Long, String>>()

    /** What the Mac answers after [ANSWER_MS]. */
    private var answer: Long? = NEW

    private fun play(test: TestScope.(FakeLink, NewSessions) -> Unit) = runTest {
        val link = FakeLink(backgroundScope) { 1_800_000_000L }
        link.show(FakeLink.Scene.NothingWaiting)
        val agents = object : AgentLink by FakeAgentLink(backgroundScope, link) {
            override suspend fun startLike(pane: Long): Long? {
                asked += pane
                delay(ANSWER_MS)
                return answer
            }
        }
        val tabs = object : TabsLink by FakeTabsLink(backgroundScope, link, FakeAgentLink(backgroundScope, link), {}) {
            override suspend fun start(new: TabOrder): Result<Long> {
                delay(ANSWER_MS)
                return answer?.let { Result.success(it) } ?: Result.failure(IllegalStateException("Couldn’t start a new session: no room."))
            }
        }
        val sessions = NewSessions(
            backgroundScope, phoneWords(), link, { agents }, { tabs },
            first = { pane, text -> told += pane to text },
            say = said::add,
        )
        backgroundScope.launch { sessions.arrivals.collect(arrived::add) }
        sessions.isAt(CLAUDE)
        test(link, sessions)
    }

    private fun TestScope.wait(millis: Long) {
        advanceTimeBy(millis)
        runCurrent()
    }

    /** The tab opens with the shell in which the agent is about to start. */
    private fun FakeLink.opensTab(kind: Pane.Kind = Pane.Kind.Shell) = change { now ->
        val tab = Tab(90, "nyx", "~/nyx", null, Layout.Leaf(NEW), listOf(Pane(NEW, "claude", kind, Pane.State.Idle)))
        now.copy(windows = now.windows.map { if (it.id == 2L) it.copy(tabs = it.tabs + tab) else it })
    }

    private fun FakeLink.startsAgent() = change { now -> now.changePane(NEW) { it.copy(kind = Pane.Kind.Agent) } }

    @Test
    fun `the new session is gone to when its agent is there`() = play { link, sessions ->
        sessions.start(CLAUDE)
        assertEquals(setOf(CLAUDE), sessions.starting.value)
        wait(ANSWER_MS)
        assertEquals("the pane is not known yet", setOf(CLAUDE), sessions.starting.value)
        link.opensTab()
        wait(3_000)
        assertEquals("only a shell is there", emptyList<Arrival>(), arrived)
        link.startsAgent()
        wait(0)
        assertEquals(listOf(Arrival(CLAUDE, 2, 90, NEW, isAgent = true)), arrived)
        assertEquals(emptySet<Long>(), sessions.starting.value)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `one that is told of before the reply is found too`() = play { link, sessions ->
        sessions.start(CLAUDE)
        link.opensTab(Pane.Kind.Agent)
        wait(ANSWER_MS)
        assertEquals(listOf(NEW), arrived.map { it.pane })
    }

    @Test
    fun `without an agent in time its terminal is gone to`() = play { link, sessions ->
        sessions.start(CLAUDE)
        wait(ANSWER_MS)
        link.opensTab()
        wait(NewSessions.AGENT_MS)
        assertEquals(listOf(Arrival(CLAUDE, 2, 90, NEW, isAgent = false)), arrived)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `a tab that never shows up is told of`() = play { _, sessions ->
        sessions.start(CLAUDE)
        wait(ANSWER_MS + NewSessions.AGENT_MS)
        assertEquals(emptyList<Arrival>(), arrived)
        assertEquals(listOf("The new tab is open on the Mac. No agent has shown up in it yet."), said)
        assertEquals(emptySet<Long>(), sessions.starting.value)
    }

    @Test
    fun `a second tap asks for nothing, and after a refusal another try is one`() = play { _, sessions ->
        answer = null
        sessions.start(CLAUDE)
        sessions.start(CLAUDE)
        wait(ANSWER_MS)
        // The link has said why.
        assertEquals(listOf(CLAUDE), asked)
        assertEquals(emptyList<String>(), said)
        assertEquals(emptySet<Long>(), sessions.starting.value)
        sessions.start(CLAUDE)
        wait(0)
        assertEquals(listOf(CLAUDE, CLAUDE), asked)
    }

    @Test
    fun `a second tap while the agent starts asks for nothing either`() = play { link, sessions ->
        sessions.start(CLAUDE)
        wait(ANSWER_MS)
        link.opensTab()
        sessions.start(CLAUDE)
        wait(1_000)
        assertEquals(listOf(CLAUDE), asked)
    }

    @Test
    fun `who went somewhere else is not taken away from there, also when they came back`() = play { link, sessions ->
        sessions.start(CLAUDE)
        wait(ANSWER_MS)
        sessions.isAt(null)
        sessions.isAt(CLAUDE)
        link.opensTab(Pane.Kind.Agent)
        wait(0)
        assertEquals(emptyList<Arrival>(), arrived)
        assertEquals(listOf("The new session is open in its own tab."), said)
    }

    @Test
    fun `one can be started from each of two agents`() = play { _, sessions ->
        sessions.start(CLAUDE)
        sessions.isAt(CODEX)
        sessions.start(CODEX)
        wait(0)
        assertEquals(listOf(CLAUDE, CODEX), asked)
        assertEquals(setOf(CLAUDE, CODEX), sessions.starting.value)
    }

    @Test
    fun `after another start of NyX the number is not taken for the new session`() = play { link, sessions ->
        sessions.start(CLAUDE)
        wait(ANSWER_MS)
        link.run.value = link.run.value.copy(number = link.run.value.number + 1)
        link.opensTab(Pane.Kind.Agent)
        wait(NewSessions.AGENT_MS)
        assertEquals(emptyList<Arrival>(), arrived)
        assertEquals(emptyList<String>(), said)
    }

    private fun order(program: String = "claude", prompt: String? = null) = TabOrder(2, "f", program, prompt = prompt)

    @Test
    fun `what was chosen at the tabs is gone to, and its first prompt is kept for it`() = play { link, sessions ->
        sessions.isAt(NewSessions.TABS)
        sessions.start(order(prompt = "Fix it"))
        assertEquals(setOf(NewSessions.TABS), sessions.starting.value)
        wait(ANSWER_MS)
        assertEquals(listOf(NEW to "Fix it"), told)
        link.opensTab()
        wait(0)
        assertEquals(emptyList<Arrival>(), arrived)
        link.startsAgent()
        wait(0)
        assertEquals(listOf(Arrival(NewSessions.TABS, 2, 90, NEW, isAgent = true)), arrived)
    }

    @Test
    fun `a shell is gone to at once, as a terminal`() = play { link, sessions ->
        sessions.isAt(NewSessions.TABS)
        sessions.start(order("shell"))
        link.opensTab()
        wait(ANSWER_MS)
        assertEquals(listOf(Arrival(NewSessions.TABS, 2, 90, NEW, isAgent = false)), arrived)
        assertEquals(emptyList<Pair<Long, String>>(), told)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `without an agent in time the terminal says that the first prompt still waits`() = play { link, sessions ->
        sessions.isAt(NewSessions.TABS)
        sessions.start(order(prompt = "Fix it"))
        link.opensTab()
        wait(ANSWER_MS + NewSessions.AGENT_MS)
        assertEquals(listOf(false), arrived.map { it.isAgent })
        assertEquals(listOf("No agent has shown up yet. Your first prompt goes to it once it has."), said)
    }

    @Test
    fun `what the Mac says against it is kept until the next try`() = play { _, sessions ->
        answer = null
        sessions.isAt(NewSessions.TABS)
        sessions.showsSheet(1)
        sessions.start(order(prompt = "Fix it"))
        wait(ANSWER_MS)
        assertNull("it stands there still", sessions.unsent.value)
        assertEquals(emptyList<String>(), said)
        assertEquals("Couldn’t start a new session: no room.", sessions.refused.value)
        assertEquals(emptySet<Long>(), sessions.starting.value)
        sessions.start(order())
        wait(0)
        assertNull(sessions.refused.value)
    }

    @Test
    fun `without its sheet a refusal is said, and the prompt is kept for the next one`() = play { _, sessions ->
        answer = null
        sessions.isAt(NewSessions.TABS)
        sessions.showsSheet(1)
        sessions.start(order(prompt = "Fix it"))
        sessions.showsSheet(null)
        wait(ANSWER_MS)
        assertEquals(listOf("Couldn’t start a new session: no room."), said)
        assertNull(sessions.refused.value)
        assertEquals("Fix it", sessions.unsent.value)
        sessions.takeUnsent()

        // The next one is open already.
        sessions.showsSheet(2)
        sessions.start(order(prompt = "Fix it"))
        sessions.showsSheet(3)
        wait(ANSWER_MS)
        assertEquals("Couldn’t start a new session: no room.", sessions.refused.value)
        assertEquals("Fix it", sessions.unsent.value)
        sessions.takeUnsent()

        // The page with the sheet was left.
        sessions.start(order(prompt = "Fix it"))
        sessions.isAt(CLAUDE)
        wait(ANSWER_MS)
        assertEquals(2, said.size)
        assertEquals("Fix it", sessions.unsent.value)
    }

    private companion object {
        const val ANSWER_MS = 300L
    }
}
