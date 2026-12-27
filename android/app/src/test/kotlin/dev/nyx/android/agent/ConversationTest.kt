package dev.nyx.android.agent

import dev.nyx.android.agent.voice.barHeight
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.StepDetail
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ConversationTest {
    private val read = Step("1", Step.Kind.Read, "Read 3 files")
    private val edit = Step("2", Step.Kind.Edit, "Edited a.ts")
    private val run = Step("3", Step.Kind.Run, "Ran tests")
    private val said = Message("4", "Done")

    @Test
    fun `reads and edits stand close, a command apart`() {
        assertTrue(closeTogether(read, edit))
        assertTrue(closeTogether(run, run))
        assertFalse(closeTogether(edit, run))
        assertFalse(closeTogether(said, edit))
        assertFalse(closeTogether(null, edit))
    }

    @Test
    fun `the end is in view when the last row is, give or take the slack`() {
        val end = ListEnd(rows = 5, lastSeen = 4, lastBottom = 1000, viewBottom = 1000)
        assertTrue(atEnd(end, slack = 20))
        assertTrue(atEnd(end.copy(lastBottom = 1020), slack = 20))
        assertFalse(atEnd(end.copy(lastBottom = 1021), slack = 20))
        assertFalse(atEnd(end.copy(lastSeen = 3, lastBottom = 900), slack = 20))
        assertTrue(atEnd(ListEnd(0, -1, 0, 1000), slack = 0))
    }

    @Test
    fun `only a scroll of the person lets go of the end`() {
        assertTrue(staysPinned(pinned = true, atEnd = false, scrolling = false))
        assertFalse(staysPinned(pinned = true, atEnd = false, scrolling = true))
        assertFalse(staysPinned(pinned = false, atEnd = false, scrolling = false))
        assertTrue(staysPinned(pinned = false, atEnd = true, scrolling = false))
    }

    @Test
    fun `new is an item, more words or another activity, not a detail that was asked for`() {
        val now = newest(listOf(read, edit), "Thinking")
        assertEquals(now, newest(listOf(read, edit.copy(detail = StepDetail.Output("x"))), "Thinking"))
        assertNotEquals(now, newest(listOf(read, edit, said), "Thinking"))
        assertNotEquals(now, newest(listOf(read, edit.copy(added = 3)), "Thinking"))
        assertNotEquals(now, newest(listOf(read, edit), "Running tests"))
    }

    @Test
    fun `news is what came after the last item that was read`() {
        assertFalse(hasNews(listOf(read, edit), "2"))
        assertTrue(hasNews(listOf(read, edit, said), "2"))
        assertFalse(hasNews(emptyList(), "2"))
        assertFalse(hasNews(listOf(read), null))
    }

    @Test
    fun `the dots start at full strength and fade in turn`() {
        for (dot in 0..2) assertEquals(1f, dotStrength(dot, 0f))
        assertEquals(0.3f, dotStrength(1, 0.5f), 0.001f)
        assertTrue(dotStrength(0, 0.5f) > dotStrength(1, 0.5f))
    }

    @Test
    fun `a bar is a dot in silence and never grows past its height`() {
        assertEquals(4f, barHeight(40f, 0f))
        assertEquals(40f, barHeight(40f, 3f))
    }
}
