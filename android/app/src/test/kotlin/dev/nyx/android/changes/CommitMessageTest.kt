package dev.nyx.android.changes

import dev.nyx.android.design.TerminalColors
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class CommitMessageTest {
    @Test
    fun `nothing but blanks is no message`() {
        assertNull(commitMessage(""))
        assertNull(commitMessage(" \n\t\n"))
    }

    @Test
    fun `a summary alone is sent trimmed`() {
        assertEquals("Fix the clock", commitMessage("\n  Fix the clock  \n\n")?.text)
    }

    @Test
    fun `the body stands apart by one empty line`() {
        assertEquals("Fix\n\nBecause.", commitMessage("Fix\nBecause.")?.text)
        assertEquals("Fix\n\nBecause.", commitMessage("Fix\n\n\nBecause.  \n")?.text)
        assertEquals("Fix\n\n  - one\n\n  - two", commitMessage("Fix\n\n  - one\n\n  - two")?.text)
    }

    @Test
    fun `a long summary is sent with a hint`() {
        assertNull(commitMessage("a".repeat(SUMMARY_LENGTH))?.hint)
        assertNotNull(commitMessage("a".repeat(SUMMARY_LENGTH + 1))?.hint)
        assertNull(commitMessage("short\n\n" + "b".repeat(200))?.hint)
    }

    @Test
    fun `what a hook printed keeps its words`() {
        val text = printed("error src/a.ts\n  31:9 'left' is never used\n")
        assertEquals("error src/a.ts\n  31:9 'left' is never used", text.text)
        val painted = text.spanStyles.map { text.text.substring(it.start, it.end) to it.item.color }
        assertEquals(listOf("error" to TerminalColors.Dark.red, "'left' is never used" to TerminalColors.Dark.brightBlack), painted)
    }
}
