package dev.nyx.android.diff

import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class CellsTest {
    private val words = phoneWords()
    private fun rows(text: String, columns: Int): List<String> {
        val breaks = breaksOf(text, columns)
        return (listOf(0) + breaks).zip(breaks + text.length).map { (from, to) -> text.substring(from, to) }
    }

    @Test
    fun `a line that fits stays whole`() {
        assertEquals(listOf("abc def"), rows("abc def", 7))
        assertEquals(listOf(""), rows("", 7))
    }

    @Test
    fun `a long line breaks after a space`() {
        assertEquals(
            listOf("  const left = token.lifetime - age - ", "SAFETY_MARGIN"),
            rows("  const left = token.lifetime - age - SAFETY_MARGIN", 44),
        )
        assertEquals(listOf("one ", "two ", "three"), rows("one two three", 5))
    }

    @Test
    fun `a space at the end of a row does not begin the next one`() {
        assertEquals(listOf("abcde ", "fgh"), rows("abcde fgh", 5))
        assertEquals(listOf("abcde   "), rows("abcde   ", 5))
    }

    @Test
    fun `a word longer than a row is broken`() {
        assertEquals(listOf("abcd", "efgh", "ij"), rows("abcdefghij", 4))
        assertEquals(listOf("a ", "bcde", "fg"), rows("a bcdefg", 4))
    }

    @Test
    fun `the room before the first word is no place to break`() {
        assertEquals(listOf("  abcd", "efgh"), rows("  abcdefgh", 6))
    }

    @Test
    fun `wide letters take two cells and are never cut`() {
        assertEquals(4, cellsOf("漢字"))
        assertEquals(2, cellsOf("🙂"))
        assertEquals(1, cellsOf("e\u0301"))
        assertEquals(listOf("漢", "字", "漢"), rows("漢字漢", 3))
        assertEquals(listOf("🙂", "🙂"), rows("🙂🙂", 2))
        // A row too small for the letter still takes one.
        assertEquals(listOf("🙂", "🙂"), rows("🙂🙂", 1))
    }

    @Test
    fun `every letter comes back and no row is too long`() {
        val text = "  if (!valid(form.card)) return showError(form, 'a rather long reason in words') // 漢字 " + "x".repeat(50)
        for (columns in 1..90) {
            val rows = rows(text, columns)
            assertEquals(text, rows.joinToString(""))
            if (columns > 1) assertTrue("$columns", rows.all { cellsOf(it.trimEnd()) <= columns })
        }
    }

    @Test
    fun `tabs become spaces up to the next stop`() {
        assertEquals("    a   b", shownText("\ta\tb", words))
        assertEquals("end", shownText("end\r", words))
        assertEquals("a·b", shownText("a\u0007b", words))
    }

    @Test
    fun `a line without an end is cut and says so`() {
        val shown = shownText("x".repeat(MAX_LETTERS + 500), words)
        assertEquals("x".repeat(MAX_LETTERS) + " … 500 more characters", shown)
        // Never through the middle of a letter.
        assertTrue(shownText("x".repeat(MAX_LETTERS - 1) + "🙂🙂", words).startsWith("x".repeat(MAX_LETTERS - 1) + " …"))
    }

    @Test
    fun `sideways goes no further than the longest line`() {
        val state = SidewaysState()
        state.limit(100f)
        assertEquals(-60f, state.drag(-60f), 0f)
        assertEquals(-40f, state.drag(-60f), 0f)
        assertEquals(100f, state.offset, 0f)
        state.limit(30f)
        assertEquals(30f, state.offset, 0f)
        assertEquals(30f, state.drag(500f), 0f)
        assertEquals(0f, state.offset, 0f)
    }
}
