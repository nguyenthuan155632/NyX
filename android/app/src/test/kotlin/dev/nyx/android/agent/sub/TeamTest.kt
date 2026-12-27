package dev.nyx.android.agent.sub

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.SubAgent.State
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TeamTest {
    private val words = phoneWords()

    private fun step(id: String, state: State, ended: Long? = null) =
        Step(id, Step.Kind.Other, id, agent = SubAgent(name = id, state = state, started = 1, ended = ended))

    private fun order(items: List<AgentItem>, asking: String? = null) = teamOf(items, asking).map { it.step.id }

    @Test
    fun `who asks comes first, then who works, then who was the last to end`() {
        val items = listOf(
            step("old", State.Done, 10), step("w1", State.Running), AgentItem.Message("m", "Hm"), Step("s", Step.Kind.Read, "Read"),
            step("new", State.Failed, 90), step("unknown", State.Done), step("w2", State.Running), step("asks", State.Running),
        )
        assertEquals(listOf("asks", "w1", "w2", "new", "old", "unknown"), order(items, "asks"))
        assertEquals(listOf("w1", "w2", "asks", "new", "old", "unknown"), order(items))
        assertEquals(listOf("asks"), teamOf(items, "asks").filter { it.asks }.map { it.step.id })
    }

    @Test
    fun `one that the Mac says twice is there once`() {
        assertEquals(listOf("a", "b"), order(listOf(step("a", State.Running), step("b", State.Running), step("a", State.Running))))
    }

    @Test
    fun `those that the Mac counts beyond the ones to be seen are counted, but not in a closed pane`() {
        val seen = listOf(SubAgent(name = "a"), SubAgent(name = "b", state = State.Done))
        assertEquals(TeamCount(3, 1, 0), TeamCount.of(seen, running = 3, closed = false))
        // The count can come after the step.
        assertEquals(TeamCount(1, 1, 0), TeamCount.of(seen, running = 0, closed = false))
        assertEquals(TeamCount(0, 1, 0), TeamCount.of(seen, running = 3, closed = true))
    }

    @Test
    fun `the way to them says how many, also when all are done`() {
        assertEquals("3 agents", TeamCount(3, 1, 0).label(short = true, words))
        assertEquals("1 agent still working", TeamCount(1, 1, 0).label(short = false, words))
        assertEquals("3 agents done", TeamCount(0, 3, 0).label(short = false, words))
        assertEquals("3 agents · 1 failed", TeamCount(0, 2, 1).label(short = false, words))
        assertEquals(null, TeamCount(0, 0, 0).label(short = true, words))
    }

    @Test
    fun `a group says how its agents do`() {
        assertEquals("3 agents · 2 working · 1 done", TeamCount(2, 1, 0).inWords(words))
        assertEquals("3 agents done", TeamCount(0, 3, 0).inWords(words))
        assertEquals("2 agents · 1 done · 1 failed", TeamCount(0, 1, 1).inWords(words))
    }
}
