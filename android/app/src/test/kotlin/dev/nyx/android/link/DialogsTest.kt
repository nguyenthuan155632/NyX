package dev.nyx.android.link

import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.fake.changePane
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

private const val NOW = 1_800_000_000L

class DialogsTest {
    private val waiting = SampleWorkspace.waiting(NOW)

    private fun after(change: (Pane) -> Pane) = waiting.changePane(11, change).withDialogs().panes().filter { it.hasDialog }.map { it.id }

    @Test
    fun `only an agent that waits without an ask has one`() {
        assertEquals(listOf(11L), after { it })
        assertEquals(emptyList<Long>(), after { it.copy(ask = SampleConversation.permission(NOW)) })
        assertEquals(emptyList<Long>(), after { it.copy(state = Pane.State.Working) })
        assertEquals(emptyList<Long>(), after { it.copy(kind = Pane.Kind.Shell) })
        assertEquals(emptyList<Long>(), after { it.copy(detail = Pane.KEPT) })
        val quiet = SampleWorkspace.quiet(NOW)
        assertSame(quiet, quiet.withDialogs())
    }

    @Test
    fun `a sentence of the Mac is kept, and what the agent calls its state is not`() {
        fun says(question: String?) = waiting.changePane(11) { it.copy(question = question) }.withDialogs().pane(11)?.dialogSays
        for (state in listOf("dialog open", "permission prompt", " ", null)) assertEquals(null, says(state))
        assertEquals("Claude needs your permission", says("Claude needs your permission"))
        assertEquals("iOS or Android?", says("iOS or Android?"))
    }
}
