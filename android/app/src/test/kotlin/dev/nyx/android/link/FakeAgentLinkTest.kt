package dev.nyx.android.link

import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeAgentSession.Scene
import dev.nyx.android.link.fake.FakeLink
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val CLAUDE = 11L

@OptIn(ExperimentalCoroutinesApi::class)
class FakeAgentLinkTest {
    private fun play(scene: FakeLink.Scene, test: TestScope.(FakeLink, FakeAgentSession) -> Unit) = runTest {
        val link = FakeLink(backgroundScope) { 1_800_000_000L }
        link.show(scene)
        val session = FakeAgentLink(backgroundScope, link) { 1_800_000_000L }.open(CLAUDE) as FakeAgentSession
        wait(FakeAgentSession.READ_MS)
        test(link, session)
    }

    private fun TestScope.wait(millis: Long) {
        advanceTimeBy(millis)
        runCurrent()
    }

    private fun FakeLink.claude() = workspace.value!!.windows[0].tabs[0].panes[0]

    @Test
    fun `it is read first, then agrees with the workspace`() {
        play(FakeLink.Scene.AgentWaiting) { link, session ->
            assertEquals(AgentStatus.Waiting, session.status.value)
            assertEquals(link.claude().question, session.ask.value?.question)
        }
        play(FakeLink.Scene.NothingWaiting) { _, session ->
            assertEquals(AgentStatus.Working("Editing timeout.test.ts"), session.status.value)
            assertNull(session.ask.value)
        }
    }

    @Test
    fun `an approval runs the command and quiets the workspace`() = play(FakeLink.Scene.AgentWaiting) { link, session ->
        session.approve(session.ask.value!!.id)
        wait(FakeLink.CHANGE_MS)
        assertNull(session.ask.value)
        assertTrue(session.status.value is AgentStatus.Working)
        assertEquals(Pane.State.Working, link.claude().state)
        wait(FakeAgentSession.STEP_MS)
        assertEquals(AgentStatus.Finished, session.status.value)
    }

    @Test
    fun `an answer to another ask does nothing`() = play(FakeLink.Scene.AgentWaiting) { _, session ->
        val old = session.ask.value!!.id
        session.show(Scene.AsksRisky)
        session.approve(old)
        session.deny(old)
        session.choose(old, 0)
        wait(FakeAgentSession.STEP_MS)
        assertEquals(true, (session.ask.value as? AgentAsk.Permission)?.risky)
    }

    @Test
    fun `a dropped link leaves the conversation and takes no answers`() = play(FakeLink.Scene.AgentWaiting) { link, session ->
        val items = session.items.value
        link.show(FakeLink.Scene.Reconnecting)
        wait(0)
        assertEquals(AgentStatus.ReadOnly(AgentStatus.Waiting), session.status.value)
        session.approve(session.ask.value!!.id)
        session.reply("Hello")
        wait(FakeAgentSession.STEP_MS)
        assertEquals(items, session.items.value)
        assertNotNull(session.ask.value)
        link.retry()
        wait(FakeLink.RECONNECT_MS)
        assertEquals(AgentStatus.Waiting, session.status.value)
    }

    @Test
    fun `a detail arrives in its step`() = play(FakeLink.Scene.NothingWaiting) { _, session ->
        session.detail("s2")
        wait(FakeAgentSession.DETAIL_MS)
        val steps = session.items.value.filterIsInstance<AgentItem.Step>()
        assertTrue(steps.single { it.id == "s2" }.detail is StepDetail.Diff)
        assertTrue(steps.filter { it.id != "s2" }.all { it.detail == null })
    }

    @Test
    fun `an agent like another starts in a tab of its own`() = runTest {
        val link = FakeLink(backgroundScope) { 1_800_000_000L }
        link.show(FakeLink.Scene.NothingWaiting)
        val agents = FakeAgentLink(backgroundScope, link, edit = link::change)
        assertTrue(Feature.NewSessions in link.features.value.orEmpty())
        val new = agents.startLike(CLAUDE)!!
        val tab = link.workspace.value!!.windows[0].tabs.last()
        assertEquals(listOf(new), tab.panes.map { it.id })
        assertEquals("~/code/api-server", tab.folder)
        assertEquals(Pane.Kind.Shell, link.workspace.value.pane(new)?.kind)
        wait(FakeAgentLink.START_MS)
        assertEquals(Pane.Kind.Agent, link.workspace.value.pane(new)?.kind)
        assertEquals("claude", link.workspace.value.pane(new)?.name)
        link.show(FakeLink.Scene.Reconnecting)
        assertNull(agents.startLike(CLAUDE))
    }

    @Test
    fun `a closed conversation is quiet`() = play(FakeLink.Scene.AgentWaiting) { _, session ->
        session.reply("Wait")
        wait(0)
        session.close()
        wait(FakeAgentSession.STEP_MS)
        assertTrue(session.status.value is AgentStatus.Working)
    }
}
