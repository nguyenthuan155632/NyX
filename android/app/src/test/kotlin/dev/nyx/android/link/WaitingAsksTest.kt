package dev.nyx.android.link

import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private const val CLAUDE = 11L

@OptIn(ExperimentalCoroutinesApi::class)
class WaitingAsksTest {
    private fun play(test: TestScope.(FakeLink, AgentLink, WaitingAsks) -> Unit) = runTest {
        val link = FakeLink(backgroundScope) { 1_800_000_000L }
        val agents = FakeAgentLink(backgroundScope, link) { 1_800_000_000L }
        test(link, agents, WaitingAsks(agents, link.workspace, backgroundScope))
    }

    private fun TestScope.wait(millis: Long) {
        advanceTimeBy(millis)
        runCurrent()
    }

    @Test
    fun `only the agents that wait are read`() = play { link, _, asks ->
        link.show(Scene.NothingWaiting)
        wait(FakeAgentSession.READ_MS)
        assertNull(asks.session(CLAUDE))

        link.show(Scene.AgentWaiting)
        wait(0)
        assertNotNull(asks.session(CLAUDE))
        assertTrue(asks.asks.value.isEmpty())
        wait(FakeAgentSession.READ_MS)
        assertEquals(setOf(CLAUDE), asks.asks.value.keys)
        assertTrue(asks.asks.value[CLAUDE] is AgentAsk.Permission)
    }

    @Test
    fun `an answer ends the reading, and leaves the conversation on the screen open`() = play { link, agents, asks ->
        link.show(Scene.AgentWaiting)
        wait(FakeAgentSession.READ_MS)
        val screen = agents.open(CLAUDE)
        assertSame(asks.session(CLAUDE), screen)

        asks.session(CLAUDE)!!.approve(asks.asks.value.getValue(CLAUDE).id)
        wait(FakeLink.CHANGE_MS)
        assertTrue(asks.asks.value.isEmpty())
        assertNull(asks.session(CLAUDE))
        wait(FakeAgentSession.STEP_MS)
        assertEquals(AgentStatus.Finished, screen.status.value)
    }

    @Test
    fun `unpairing ends every reading`() = play { link, _, asks ->
        link.show(Scene.AgentWaiting)
        wait(FakeAgentSession.READ_MS)
        link.unpair()
        wait(0)
        assertTrue(asks.asks.value.isEmpty())
        assertNull(asks.session(CLAUDE))
    }
}
