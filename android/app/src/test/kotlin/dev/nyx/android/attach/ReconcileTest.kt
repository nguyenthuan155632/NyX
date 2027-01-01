package dev.nyx.android.attach

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.PictureRef
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** What was sent from here stands in the conversation exactly once, whatever the Mac makes of it. */
class ReconcileTest {
    private val before = listOf(Prompt("p1", "go on"), Message("m1", "Done."))
    private val echoes = Echoes().also { it.tell(before, emptyMap()) }

    private fun sent(text: String): String = echoes.add(text).also { echoes.change(it, Echo.State.Sent) }

    /** The rows once the Mac tells [items]. */
    private fun told(vararg items: AgentItem): List<Pair<String, String>> {
        val all = before + items
        echoes.tell(all, placesOf(all, echoes.all, echoes.places))
        return rows(all)
    }

    private fun settle(vararg items: AgentItem, idle: Boolean = false): List<Pair<String, String>> {
        val all = before + items
        echoes.settle(all, idle)
        return rows(all)
    }

    private fun rows(items: List<AgentItem>) =
        withEchoes(items, echoes.all, echoes.places).drop(before.size).map { it.id to ((it as? Prompt)?.text ?: (it as Message).markdown) }

    @Test
    fun `it is at the end at once, and the prompt of the Mac takes its place and its name`() {
        val echo = echoes.add("Fix the login")
        assertEquals(listOf(echo to "Fix the login"), told())
        assertEquals("before the Mac has answered", listOf(echo to "Fix the login"), told(Prompt("p2", "Fix the login")))
        assertTrue(echoes.all.isEmpty())
        assertEquals(listOf(echo to "Fix the login", "m2" to "Yes."), told(Prompt("p2", "Fix the login"), Message("m2", "Yes.")))
    }

    @Test
    fun `the same words from before are another prompt`() {
        val echo = sent("go on")
        assertEquals(listOf(echo to "go on"), told())
        assertEquals(1, echoes.all.size)
    }

    @Test
    fun `it is known again when an agent or the Mac changed it a little`() {
        val changed = mapOf(
            "look  at this\n" to Prompt("a", "[Image #1] look at this", listOf(PictureRef("x"))),
            "read it" to Prompt("b", "@/tmp/nyx/notes.txt\nread it"),
            "" to Prompt("c", "[Image #2]", listOf(PictureRef("y"))),
            "/review the last commit" to Prompt("d", "/review the last commit "),
            "word ".repeat(30) + "end" to Prompt("e", "word ".repeat(20).trim() + "…"),
            "Fix the login on the phone, please" to Prompt("f", "Fix the login on the phone"),
        )
        for ((text, prompt) in changed) {
            val echo = sent(text)
            assertEquals(echo to prompt.text, told(prompt).single())
            assertTrue(echoes.all.isEmpty())
        }
    }

    @Test
    fun `one that is queued takes the place, and keeps it when the agent reads it`() {
        val echo = sent("Also run the linter")
        val all = before + Prompt("queued:1", "Also run the linter", queued = true)
        echoes.tell(all, placesOf(all, echoes.all, echoes.places))
        assertEquals(true, (withEchoes(all, echoes.all, echoes.places).last() as Prompt).queued)
        assertEquals(listOf(echo to "Also run the linter"), told(Prompt("queued:1", "Also run the linter")))
    }

    @Test
    fun `the pictures stay while it is queued with their labels only`() {
        val echo = echoes.add("look", listOf(Attached(4, Attached.State.There("u"))))
        fun row(prompt: Prompt): Prompt {
            val all = before + prompt
            val found = placesOf(all, echoes.all, echoes.places)
            // In the frame in which it comes, and in those after it.
            val first = withEchoes(all, echoes.all, found, echoes.told).last()
            echoes.tell(all, found)
            assertEquals(first, withEchoes(all, echoes.all, echoes.places, echoes.told).last())
            return first as Prompt
        }
        val waits = row(Prompt("queued:1", "[Image #1] look", queued = true))
        assertEquals(listOf(echo, "look", true, listOf("local 4")), listOf(waits.id, waits.text, waits.queued, waits.pictures.map { it.id }))
        val read = row(Prompt("queued:1", "[Image #1] look", listOf(PictureRef("x"))))
        assertEquals(listOf(echo, false, listOf("x")), listOf(read.id, read.queued, read.pictures.map { it.id }))
    }

    @Test
    fun `one that waits and is taken back at the Mac goes, and does not come back`() {
        sent("Also run the linter")
        val waits = Prompt("queued:1", "Also run the linter", queued = true)
        assertEquals(1, told(waits).size)
        // The Mac tells all of it anew.
        assertEquals(emptyList<Any>(), told())
        assertEquals(emptyList<Any>(), settle(idle = true))
        assertEquals(listOf("m2"), told(Message("m2", "Done.")).map { it.first })
    }

    @Test
    fun `an id that comes again in another conversation is another prompt`() {
        sent("one")
        assertEquals("echo 1", told(Prompt("queued:9", "one")).single().first)
        echoes.tell(emptyList(), placesOf(emptyList(), echoes.all, echoes.places))
        assertEquals("not read yet", 1, echoes.places.size)
        told(Message("m9", "A new one."))
        val echo = sent("two")
        assertEquals(listOf("m9", echo), told(Message("m9", "A new one."), Prompt("queued:9", "two")).map { it.first })
        assertTrue(echoes.all.isEmpty())
    }

    @Test
    fun `two in a row keep their order, also with the same words`() {
        val (first, second) = listOf(sent("again"), sent("again"))
        assertEquals(listOf(first to "again", second to "again"), told())
        assertEquals(listOf(first to "again", second to "again"), told(Prompt("p2", "again")))
        assertEquals(listOf(second), echoes.all.map { it.id })
        assertEquals(listOf(first to "again", second to "again"), told(Prompt("p2", "again"), Prompt("p3", "again")))
    }

    @Test
    fun `what was typed at the Mac meanwhile takes no place`() {
        val echo = sent("Fix the login")
        val typed = Prompt("p2", "What time is it?")
        assertEquals(listOf("p2" to "What time is it?", echo to "Fix the login"), told(typed))
        assertEquals(listOf("p2" to "What time is it?", echo to "Fix the login"), told(typed, Prompt("p3", "Fix the login")))
        assertEquals("nothing is left for later", listOf("p2" to "What time is it?", echo to "Fix the login"), settle(typed, Prompt("p3", "Fix the login")))
    }

    @Test
    fun `once the agent has nothing to do the next prompt takes the place, whatever it says`() {
        val (first, second) = listOf(sent("one two three"), sent("four five six"))
        val other = Prompt("p2", "something else")
        assertEquals(3, told(other).size)
        assertEquals("what is typed at the Mac while the agent works is not it", 3, settle(other).size)
        assertEquals(listOf(first to "something else", second to "four five six"), settle(other, idle = true))
        assertEquals("the second waits for its own", listOf(second), echoes.all.map { it.id })
    }

    @Test
    fun `what was not sent, or may not have been, gives its place to nothing else`() {
        val waiting = echoes.add("with a picture", state = Echo.State.Waiting)
        val unsure = echoes.add("hello there").also { echoes.change(it, Echo.State.Unsure("lost")) }
        val same = Prompt("p2", "with a picture")
        assertEquals(listOf("p2" to "with a picture", waiting to "with a picture", unsure to "hello there"), settle(same, idle = true))
        // It did arrive.
        assertEquals(listOf("p2", unsure, waiting), told(same, Prompt("p3", "hello there")).map { it.first })
    }

    @Test
    fun `what may not have been sent and was said again is there once`() {
        val lost = echoes.add("go on").also { echoes.change(it, Echo.State.Unsure("lost")) }
        val again = sent("go on")
        assertEquals("one prompt is that of the second", listOf(again, lost), told(Prompt("p2", "go on")).map { it.first })
        assertEquals("both arrived", listOf(again, lost), told(Prompt("p2", "go on"), Prompt("p3", "go on")).map { it.first })
        assertTrue(echoes.all.isEmpty())
    }

    @Test
    fun `one that is much like it does not take what may not have been sent away`() {
        val unsure = echoes.add("fix test a").also { echoes.change(it, Echo.State.Unsure("lost")) }
        val sending = echoes.add("fix test c")
        assertEquals(listOf("p2", unsure, sending), told(Prompt("p2", "fix test b")).map { it.first })
    }

    @Test
    fun `it does not wait for ever when the conversation went far on while nobody looked`() {
        val echo = sent("hello there")
        val far = List(200) { Message("n$it", "Step $it") }
        echoes.settle(far.take(3), idle = false)
        assertTrue("it may only just have begun", echoes[echo] != null)
        echoes.settle(far, idle = false)
        assertTrue(echoes[echo] == null)
    }

    @Test
    fun `a prompt with another word in it is another one`() {
        val echo = sent("fix test a")
        assertEquals(listOf("p2" to "fix test b", echo to "fix test a"), told(Prompt("p2", "fix test b")))
        val path = sent("/etc/hosts/a")
        assertEquals(listOf("p2", "p3", echo, path), told(Prompt("p2", "fix test b"), Prompt("p3", "/etc/hosts/b")).map { it.first })
    }

    @Test
    fun `a command for the shell is known again by the space that the Mac puts into it`() {
        val echo = sent("!ls -a")
        assertEquals(listOf(echo to "! ls -a"), told(Prompt("p2", "! ls -a")))
    }

    @Test
    fun `what waited for its pictures gives its place to nothing that was typed meanwhile`() {
        val echo = echoes.add("go on", state = Echo.State.Waiting)
        val later = sent("and test it")
        val typed = arrayOf<AgentItem>(Prompt("p2", "go on"), Prompt("p3", "something else"), Prompt("p4", "and test it"))
        told(*typed)
        echoes.change(echo, Echo.State.Sending)
        echoes.change(echo, Echo.State.Sent)
        val all = listOf("p2" to "go on", "p3" to "something else", later to "and test it", echo to "go on")
        assertEquals(all, told(*typed))
        assertEquals(all, settle(*typed, idle = true))
        assertEquals("nothing that was sent after it was told", Echo.State.Sent, echoes[echo]?.state)
        assertEquals(all, told(*typed, Prompt("p5", "go on")))
        assertTrue(echoes.all.isEmpty())
    }

    @Test
    fun `what the agent went past says so instead of going without a word`() {
        val (first, second) = listOf(sent("one two three"), sent("four five six"))
        val told = Prompt("p2", "four five six")
        assertEquals(2, settle(told, idle = false).size)
        assertEquals(Echo.State.Sent, echoes[first]?.state)
        assertEquals(listOf(second, first), settle(told, idle = true).map { it.first })
        assertTrue(echoes[first]?.state is Echo.State.Unsure)
        // It came late.
        assertEquals(listOf(second, first), told(told, Prompt("p3", "one two three")).map { it.first })
        assertTrue(echoes.all.isEmpty())
        val last = sent("seven")
        echoes.settle(before, idle = true)
        assertEquals("the agent may only be slow", Echo.State.Sent, echoes[last]?.state)
        echoes.settle(before, idle = true, long = true)
        assertTrue(echoes[last]?.state is Echo.State.Unsure)
    }

    @Test
    fun `what was put together at the Mac is not there twice`() {
        sent("one")
        sent("two")
        val both = Prompt("p2", "one\ntwo and more")
        assertEquals(3, told(both).size)
        assertEquals(2, settle(both).size)
        assertEquals("the words alone say nothing", listOf("two"), echoes.all.map { it.text })
    }

    @Test
    fun `one that was refused is gone`() {
        val (first, second) = listOf(sent("one"), sent("two"))
        echoes.remove(first)
        assertEquals(listOf(second to "two"), told())
    }

    @Test
    fun `a command that leaves no trace goes once the agent has nothing to do`() {
        sent("/clear")
        assertEquals(1, settle(idle = false).size)
        assertEquals(0, settle(idle = true).size)
        // It was the end of the conversation.
        val said = sent("hello there")
        val new = listOf<AgentItem>(Message("n1", "Hello."))
        echoes.settle(new, idle = true)
        assertTrue(echoes[said] == null && echoes.places.isEmpty())
    }

    @Test
    fun `the first prompt of a new agent takes the place of what was written for it`() {
        val echo = echoes.add("Fix the login", state = Echo.State.First)
        assertEquals(listOf(echo to "Fix the login"), told())
        assertEquals(listOf(echo to "Fix the login"), told(Prompt("p2", "Fix the login")))
        assertTrue(echoes.all.isEmpty())
        echoes.giveUp(echo, "too late")
        assertTrue(echoes.all.isEmpty())
    }
}
