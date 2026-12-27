package dev.nyx.android.link.real

import org.junit.Assert.assertEquals
import org.junit.Test

class PlainNamesTest {
    @Test
    fun `the mark of a program that works is no part of its name`() {
        assertEquals("Claude Code", "◑ Claude Code".plainName())
        assertEquals("Read the notes", "✳ Read the notes".plainName())
        assertEquals("codex", "⠙ codex".plainName())
        assertEquals("Read the notes", "✳\uFE0E Read the notes".plainName())
    }

    @Test
    fun `every other name stays as it is`() {
        for (name in listOf("api-server", "~/work", "★ mine", "✳", "·", "", "a · b", "⠙codex")) assertEquals(name, name.plainName())
    }
}
