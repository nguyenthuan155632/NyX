package dev.nyx.android.agent.steps

import dev.nyx.android.diff.DiffRow
import dev.nyx.android.diff.Language
import dev.nyx.android.diff.Token
import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.EditLine
import dev.nyx.android.link.EditLine.Kind.Added
import dev.nyx.android.link.EditLine.Kind.Gap
import dev.nyx.android.link.EditLine.Kind.Removed
import dev.nyx.android.link.EditLine.Kind.Same
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class EditRowsTest {
    private val words = phoneWords()
    @Test
    fun `an edit has the colours of its language, each side its own`() {
        val rows = editRows(
            listOf(
                EditLine(Removed, "/* old", 1),
                EditLine(Added, "const a = 1", 1),
                EditLine(Gap, ""),
                EditLine(Same, "return", 9),
            ),
            Language.Script,
            words,
        )
        val lines = rows.filterIsInstance<DiffRow.Line>()
        assertEquals(listOf(DiffLine.Kind.Removed, DiffLine.Kind.Added, DiffLine.Kind.Context), lines.map { it.kind })
        assertEquals(listOf(Token.Comment), lines[0].spans.map { it.token })
        assertEquals("the comment is open on the old side only", Token.Keyword, lines[1].spans.first().token)
        assertEquals(Token.Keyword, lines[2].spans.first().token)
        assertEquals(DiffRow.Skipped, rows[2])
    }

    @Test
    fun `a long edit ends with how much more there is`() {
        val rows = editRows(List(121) { EditLine(Added, "x", it) }, language = null, words)
        assertEquals(121, rows.size)
        assertEquals(DiffRow.Notice("1 more line"), rows.last())
    }
}
