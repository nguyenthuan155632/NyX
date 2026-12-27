package dev.nyx.android.agent.commands

import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.fake.SampleCommands
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CommandWordsTest {
    private val all = SampleCommands.all
    private fun like(typed: String) = all.like(typed).map { it.name }
    private fun meant(text: String) = all.meantBy(text)?.name
    private fun called(name: String) = all.single { it.name == name }

    @Test
    fun `only a slash at the very beginning is a command, and only up to a space`() {
        assertEquals("/", nameTyped("/"))
        assertEquals("/db:migrate", nameTyped("/db:migrate"))
        for (text in listOf("", " /clear", "see /clear", "/clear ", "/compact keep it", "/clear\n", "a\n/clear")) assertNull(text, nameTyped(text))
    }

    @Test
    fun `what begins with the letters comes first, then other names and words, then what has them inside`() {
        assertEquals(all.map { it.name }, like("/"))
        assertEquals(listOf("/clear"), like("/cl"))
        assertEquals(listOf("/compact", "/context", "/usage", "/release-check"), listOf("/co", "/check").flatMap(::like))
        assertEquals("by another name", listOf("/clear"), like("/res"))
        assertEquals("by a word of it", listOf("/db:migrate"), like("/mig"))
        assertEquals("in the middle", listOf("/compact"), like("/mpac"))
        assertEquals(listOf("/model"), like("/MOD"))
        assertEquals(emptyList<String>(), like("/zzz"))
    }

    @Test
    fun `the marks a Vietnamese keyboard makes of the letters do not hide a command`() {
        assertEquals("s after e", like("/re"), like("/ré"))
        assertEquals("dd", listOf("/db:migrate"), listOf(AgentCommand("/add"), called("/db:migrate")).like("/đb").map { it.name })
        assertEquals("/clear", meant("/clẻ"))
        assertEquals(emptyList<String>(), like("/zzé"))
        assertNull("another word stays one", meant("/đường/a.txt"))
    }

    @Test
    fun `a part of a name is never sent`() {
        assertEquals("/clear", meant("/cl"))
        assertEquals("/clear", meant("/Clear"))
        assertEquals("/clear", meant("/cl the rest"))
        assertEquals("/clear", meant("/res"))
        assertEquals("/release-check", meant("/releasec"))
        assertEquals("/release-check", meant("/check"))
        assertEquals("/db:migrate", meant("/mig"))
    }

    @Test
    fun `a whole name is, and what is like none`() {
        for (text in listOf("/clear", "/clear now", "/new", "/cost ", "/db:migrate users", "/migrate", "/zzz", "/tmp/a.txt", "/", "/ clear", "clear", "", "say /cl")) {
            assertNull(text, meant(text))
        }
        assertNull("nobody knows any", emptyList<AgentCommand>().meantBy("/cl"))
    }

    @Test
    fun `taking one writes its whole name, with room for what can follow`() {
        assertEquals("/clear ", completed(called("/clear"), "/cl"))
        assertEquals("/standup", completed(called("/standup"), "/st"))
        assertEquals("/usage", completed(called("/usage"), "/cost"))
        assertEquals("/compact keep the plan", completed(called("/compact"), "/com  keep the plan"))
    }

    @Test
    fun `only a menu without anything after it leads to the terminal`() {
        assertTrue(all.opensMenu("/model"))
        assertTrue(all.opensMenu(" /cost "))
        assertFalse(all.opensMenu("/model opus"))
        assertFalse(all.opensMenu("/clear"))
        assertFalse(all.opensMenu("/zzz"))
    }

    @Test
    fun `they are asked for once, and again after a minute or when nobody could answer`() = runTest {
        var now = 0L
        var asked = 0
        var answer: List<AgentCommand>? = null
        val book = CommandBook({ now }) { asked++; answer }
        book.look()
        assertFalse("without the connection nobody knows", book.isEmpty)
        answer = all
        repeat(3) { book.look() }
        assertEquals(2, asked)
        assertEquals(all, book.all)
        now = CommandBook.KEPT_MS
        answer = emptyList()
        book.look()
        assertEquals(3, asked)
        assertTrue(book.isEmpty)
    }
}
