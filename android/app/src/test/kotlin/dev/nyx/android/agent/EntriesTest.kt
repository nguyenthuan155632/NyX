package dev.nyx.android.agent

import dev.nyx.android.agent.steps.stepsInWords
import dev.nyx.android.agent.steps.targetOf
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class EntriesTest {
    private val words = phoneWords()
    private fun step(id: String, kind: Step.Kind = Step.Kind.Run, title: String = "Ran $id") = Step(id, kind, title)
    private fun keys(items: List<dev.nyx.android.link.AgentItem>, known: StepKeys = StepKeys()) = entriesOf(items, known).map { it.key }

    @Test
    fun `steps fold until somebody says something`() = assertEquals(
        listOf("p", "steps 1", "m", "steps 3"),
        keys(listOf(Prompt("p", "Go"), step("1"), step("2"), Message("m", "Hm"), step("3"))),
    )

    @Test
    fun `a group keeps its key when earlier steps are read and when the first ones go`() {
        val known = StepKeys()
        assertEquals(listOf("steps 2", "m"), keys(listOf(step("2"), step("3"), Message("m", "Hm")), known))
        assertEquals(listOf("steps 2", "m"), keys(listOf(step("1"), step("2"), step("3"), Message("m", "Hm")), known))
        assertEquals(listOf("steps 2", "m"), keys(listOf(step("3"), Message("m", "Hm")), known))
    }

    @Test
    fun `two parts of a group that was split have keys of their own`() {
        val known = StepKeys()
        keys(listOf(step("1"), step("2")), known)
        assertEquals(listOf("steps 1", "m", "steps 2"), keys(listOf(step("1"), Message("m", "Hm"), step("2")), known))
    }

    @Test
    fun `folded steps are counted, a file once`() {
        val edit = step("e", Step.Kind.Edit, "Edited a.ts")
        val steps = listOf(
            step("r", Step.Kind.Read, "Read 3 files"), step("s", Step.Kind.Read, "Read b.ts"),
            edit, edit.copy(id = "f"), edit.copy(id = "g", title = "Edited c.ts"), step("1"), step("2"),
        )
        assertEquals("Read 4 files, edited 2, ran 2 commands", stepsInWords(steps, words))
        assertEquals("Edited 1 file, ran 1 command", stepsInWords(listOf(edit, step("1")), words))
        assertEquals("Searched 2 times", stepsInWords(List(2) { step("$it", Step.Kind.Search, "Searched for x") }, words))
        assertEquals("Ran 1", stepsInWords(listOf(step("1")), words))
    }

    @Test
    fun `a title is what was done, and to what`() {
        assertEquals("Ran" to "pnpm test auth", targetOf("Ran pnpm test auth"))
        assertNull(targetOf("Thinking"))
    }
}
