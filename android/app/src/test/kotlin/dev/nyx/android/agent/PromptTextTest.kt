package dev.nyx.android.agent

import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.PictureRef
import org.junit.Assert.assertEquals
import org.junit.Test

class PromptTextTest {
    @Test
    fun `what stands for a picture is not shown beside it`() {
        assertEquals("what is this?", withoutMarkers("[Image #1] what is this?"))
        assertEquals("compare with this", withoutMarkers("compare [Image #1] with [Image #12] this"))
        assertEquals("", withoutMarkers("[Image #1] [Image #2]"))
        assertEquals("first\n  code  here", withoutMarkers("[Image #3]\nfirst\n  code  here"))
        assertEquals("[Image 1] stays", withoutMarkers("[Image 1] stays"))
    }

    @Test
    fun `without a picture the text is what was typed`() {
        val text = "why does it write [Image #1]?"
        assertEquals(text, Prompt("1", text).said)
        assertEquals("why does it write ?", Prompt("1", text, listOf(PictureRef("a", "a", PictureRef.Source.Prompt, 1, 1))).said)
    }
}
