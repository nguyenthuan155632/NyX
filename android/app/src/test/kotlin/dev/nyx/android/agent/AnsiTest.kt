package dev.nyx.android.agent

import dev.nyx.android.agent.steps.Run
import dev.nyx.android.agent.steps.lastLines
import dev.nyx.android.agent.steps.parseAnsi
import org.junit.Assert.assertEquals
import org.junit.Test

class AnsiTest {
    private val esc = "\u001b"

    @Test
    fun `plain text is one run`() = assertEquals(listOf(Run("a\n\tb")), parseAnsi("a\n\tb"))

    @Test
    fun `colours, bold and dim`() = assertEquals(
        listOf(Run("a", 1), Run("b", 1, bold = true), Run("c"), Run("d", 10), Run("e", dim = true)),
        parseAnsi("$esc[31ma$esc[1mb$esc[0mc$esc[92md$esc[39;2me"),
    )

    @Test
    fun `an empty code resets`() = assertEquals(listOf(Run("a", 2), Run("b")), parseAnsi("$esc[32ma$esc[mb"))

    @Test
    fun `other palettes do not disturb what follows them`() = assertEquals(
        listOf(Run("a", 9), Run("b"), Run("c", bold = true)),
        parseAnsi("$esc[38;5;9ma$esc[38;5;200mb$esc[38;2;1;2;3;1mc"),
    )

    @Test
    fun `what only a terminal can do is left out`() =
        assertEquals("abcde", parseAnsi("a$esc[2Kb$esc]8;;http://x\u0007c$esc]0;t$esc\\d\r\u0007$esc[?25le").joinToString("") { it.text })

    @Test
    fun `the last lines and how many are missing`() {
        assertEquals("a\nb" to 0, lastLines("a\nb\n", 2))
        assertEquals("c\nd" to 2, lastLines("a\nb\nc\nd\n\n", 2))
    }
}
