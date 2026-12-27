package dev.nyx.android.agent.sub

import dev.nyx.android.agent.StatusLine
import dev.nyx.android.agent.StatusTone
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.SubAgent
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SubWordsTest {
    private val words = phoneWords()
    private val agent = SubAgent("a", "Read the cart", "Explore", "Haiku 5.5", steps = 3, started = 100)

    @Test
    fun `it says what is known of it, and its time runs until it ends`() {
        assertEquals("Explore · Haiku 5.5 · 3 steps · 45 s", agent.facts(145, words))
        assertEquals("Explore · Haiku 5.5 · 1 step · 2 min 5 s", agent.copy(steps = 1, state = SubAgent.State.Done, ended = 225).facts(9_000, words))
        // The clock of the Mac may be ahead.
        assertEquals("0 s", SubAgent(name = "x", started = 100).facts(90, words))
        assertEquals(null, SubAgent(name = "x", state = SubAgent.State.Done, started = 100).facts(900, words))
        assertEquals("1 h 5 min", lasted(3_910, words))
    }

    @Test
    fun `its row ends with its time, or with how it does when nobody knows that`() {
        assertEquals("45 s", agent.ending(145, words, closed = false))
        assertEquals("Failed · 8 s", agent.copy(state = SubAgent.State.Failed, ended = 108).ending(900, words, closed = false))
        assertEquals("Done", SubAgent(name = "x", state = SubAgent.State.Done).ending(900, words, closed = false))
        assertEquals("Closed", agent.ending(145, words, closed = true))
    }

    @Test
    fun `nothing runs on in a closed pane`() {
        assertEquals("Explore · Haiku 5.5 · 3 steps", agent.facts(145, words, closed = true))
        assertEquals("Explore · Haiku 5.5 · 3 steps · 25 s", agent.copy(state = SubAgent.State.Done, ended = 125).facts(145, words, closed = true))
        assertEquals(StatusLine("Closed", StatusTone.Quiet), subStatusLine(agent, AgentStatus.Working(), 145, words, closed = true))
        assertEquals("Done · 3 steps · 25 s", subStatusLine(agent.copy(state = SubAgent.State.Done, ended = 125), AgentStatus.Finished, 145, words, closed = true).text)
    }

    @Test
    fun `the line under its name`() {
        fun line(status: AgentStatus, of: SubAgent? = agent) = subStatusLine(of, status, 145, words)
        assertEquals(StatusLine("Working · 3 steps · 45 s", StatusTone.Working), line(AgentStatus.Working()))
        assertEquals(StatusLine("Failed · 3 steps", StatusTone.Stopped), line(AgentStatus.Unavailable, agent.copy(state = SubAgent.State.Failed)))
        assertEquals(StatusLine("Waiting for you", StatusTone.Waiting), line(AgentStatus.Waiting))
        assertEquals("Not connected", line(AgentStatus.ReadOnly(null)).text)
        assertEquals("Nothing to read here", line(AgentStatus.Unavailable, null).text)
    }
}
