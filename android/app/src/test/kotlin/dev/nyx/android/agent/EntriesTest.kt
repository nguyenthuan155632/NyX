package dev.nyx.android.agent

import dev.nyx.android.agent.steps.stepsInWords
import dev.nyx.android.agent.steps.targetOf
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Notice
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.link.NoticeKind
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.fake.SampleAnswers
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

    /** The Mac names it after the tool that was refused, whose step stands before it. */
    @Test
    fun `what was said instead of a yes is a bubble of its own`() {
        val refused = step("t1", title = "Denied npm i").copy(failed = true)
        val entries = entriesOf(listOf(refused, Prompt("t1:said", "use pnpm"), step("t2")), StepKeys())
        assertEquals(listOf("steps t1", "t1:said", "steps t2"), entries.map { it.key })
        assertEquals("use pnpm", (entries[1] as Entry.Said).prompt.said)
    }

    @Test
    fun `a subagent stands for itself between the steps`() {
        val agent = step("a").copy(agent = SubAgent(name = "Read the cart"))
        val entries = entriesOf(listOf(step("1"), agent, step("2"), step("3")), StepKeys())
        assertEquals(listOf("steps 1", "steps a", "steps 2"), entries.map { it.key })
        assertEquals("Read the cart", (entries[1] as Entry.Agents).steps.single().agent?.name)
    }

    @Test
    fun `subagents started one after the other are one row, which keeps its key as more come`() {
        fun agent(id: String) = step(id).copy(agent = SubAgent(name = id))
        val known = StepKeys()
        assertEquals(listOf("steps a"), keys(listOf(agent("a")), known))
        val items = listOf(agent("a"), agent("b"), Message("m", "Hm"), agent("c"))
        val entries = entriesOf(items, known)
        assertEquals(listOf("steps a", "m", "steps c"), entries.map { it.key })
        assertEquals(listOf("a", "b"), (entries[0] as Entry.Agents).steps.map { it.id })
    }

    /** The Mac says so of a step now. Before, only its title told. */
    @Test
    fun `a step that is not over is counted as one, whatever its title`() {
        assertEquals("Ran 1 command, 1 not done yet", stepsInWords(listOf(step("1"), step("2").copy(pending = true)), words))
    }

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
        val reading = step("r", Step.Kind.Read, "Read session.ts").copy(pending = true)
        assertEquals("Edited 1 file, 1 not done yet", stepsInWords(listOf(edit, reading), words))
        assertEquals("Searched 2 times", stepsInWords(List(2) { step("$it", Step.Kind.Search, "Searched for x") }, words))
        assertEquals("Ran 1", stepsInWords(listOf(step("1")), words))
    }

    @Test
    fun `what was denied or is not done yet was not done`() {
        val denied = step("d", title = "Denied npm i").copy(failed = true)
        val waits = step("w", title = "Run npm test")
        assertEquals("Ran 1 command, 1 denied, 1 not done yet", stepsInWords(listOf(step("1"), denied, waits), words))
        val doing = listOf("Edit a.ts", "Write b.ts", "Search for x", "Ask: Which one?", "Use browser").map { step(it, Step.Kind.Other, it) }
        assertEquals("5 not done yet", stepsInWords(doing, words))
        assertEquals("2 denied", stepsInWords(listOf(denied, denied.copy(id = "e", kind = Step.Kind.Edit)), words))
        assertEquals("Denied npm i", stepsInWords(listOf(denied), words))
        assertEquals("Denied" to "npm i", targetOf(denied.title))
    }

    @Test
    fun `a title is what was done, and to what`() {
        assertEquals("Ran" to "pnpm test auth", targetOf("Ran pnpm test auth"))
        assertNull(targetOf("Thinking"))
    }

    @Test
    fun `a prompt of Pilot is the words of the person, and what they pointed at`() {
        val said = entriesOf(SampleAnswers.pointed(), StepKeys()).filterIsInstance<Entry.Said>()
        assertEquals(listOf("hello", "Does this come from that? 😀"), said.map { it.words })
        assertEquals(listOf("A", "AB"), said.map { of -> of.pointed.joinToString("") { "${it.letter}" } })
    }

    @Test
    fun `a thought is among the steps of its stretch`() {
        val entries = entriesOf(listOf(Thought("t"), step("1"), Thought("u"), Message("m", "Hm"), Thought("v")), StepKeys())
        assertEquals(listOf("steps t", "m", "steps v"), entries.map { it.key })
        assertEquals(listOf("t", "1", "u"), (entries[0] as Entry.Steps).work.map { it.id })
        assertEquals(listOf("1"), (entries[0] as Entry.Steps).steps.map { it.id })
    }

    @Test
    fun `a thought between subagents does not part them`() {
        fun agent(id: String) = step(id).copy(agent = SubAgent(name = id))
        val entries = entriesOf(listOf(agent("a"), Thought("t"), agent("b"), step("1")), StepKeys())
        assertEquals(listOf("steps a", "steps t"), entries.map { it.key })
        assertEquals(listOf("a", "b"), (entries[0] as Entry.Agents).steps.map { it.id })
        assertEquals(listOf("t", "1"), (entries[1] as Entry.Steps).work.map { it.id })
    }

    @Test
    fun `a notice stands between the steps, and one without a word is left out`() = assertEquals(
        listOf("steps 1", "n", "steps 2", "w"),
        keys(
            listOf(
                step("1"), Notice("n", NoticeKind.Task, "Build completed"), step("2"), Notice("e", NoticeKind.Info),
                AgentItem.Unknown("x"), Notice("w", NoticeKind.Interrupted),
            ),
        ),
    )

    @Test
    fun `a folded line names the thoughts, and how long they took if that is known`() {
        assertEquals("Thought for 10s, ran 1", stepsInWords(listOf(Thought("t", seconds = 10), step("1")), words))
        assertEquals("Thought, ran 2 commands", stepsInWords(listOf(Thought("t"), step("1"), step("2")), words))
        assertEquals("Thought for 1m 5s", stepsInWords(listOf(Thought("t", seconds = 60), Thought("u", seconds = 5)), words))
    }

    @Test
    fun `a notice says its title, or what it is about`() {
        fun said(kind: NoticeKind, title: String? = null, text: String? = null) = noticeInWords(Notice("n", kind, title, text), words)
        assertEquals("Worked for 51s", said(NoticeKind.Worked, "Worked for 51s"))
        assertEquals("Message from reviewer", said(NoticeKind.Agent, "reviewer"))
        assertEquals("Summary of the conversation so far", said(NoticeKind.Summary, text = "It went well."))
        assertEquals("Note", said(NoticeKind.Info, text = "Something"))
        assertNull(said(NoticeKind.Info))
    }
}
