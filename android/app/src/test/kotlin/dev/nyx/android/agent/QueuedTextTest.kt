package dev.nyx.android.agent

import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.PictureRef
import org.junit.Assert.assertEquals
import org.junit.Test

/** While a prompt waits, the Mac has only labels for its pictures and paths for its files. */
class QueuedTextTest {
    private fun said(text: String, queued: Boolean = true, pictures: Int = 0) =
        Prompt("p", text, List(pictures) { PictureRef("$it") }, queued = queued).said

    @Test
    fun `labels and paths are not what was said`() {
        assertEquals("look at this", said("[Image #1] look at this"))
        assertEquals("read it", said("@/Users/me/up loads/notes.txt\nread it"))
        assertEquals("ask @anna about @/tmp/a", said("ask @anna about @/tmp/a"))
        assertEquals("look at this", said("[Image #1] look at this", queued = false, pictures = 1))
        assertEquals("typed like this", "[Image #1] look", said("[Image #1] look", queued = false))
    }

    @Test
    fun `a prompt of nothing else is still there`() {
        assertEquals("[Image #1]", said("[Image #1]"))
        assertEquals("", said("[Image #1]", pictures = 1))
    }
}
