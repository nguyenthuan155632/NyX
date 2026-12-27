package dev.nyx.android.diff

import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.DiffLine.Kind
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding.Side
import dev.nyx.android.link.Hunk
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.link.fake.hunksOf
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class DiffRowsTest {
    private val words = phoneWords()
    private fun lines(rows: List<DiffRow>) = rows.filterIsInstance<DiffRow.Line>()

    @Test
    fun `a removed line has its old number, the others the new one`() {
        val rows = lines(diffRows(SampleChanges.timeout, words))
        assertEquals(listOf(28, 29, 30, 29, 30, 31, 32, 33), rows.take(8).map { it.number })
        assertEquals(listOf(Kind.Context, Kind.Removed, Kind.Removed, Kind.Added), rows.take(4).map { it.kind })
    }

    @Test
    fun `a gap stands between hunks and not after the last`() {
        val rows = diffRows(SampleChanges.timeout, words)
        assertEquals(3, rows.count { it is DiffRow.Head })
        assertEquals(2, rows.count { it is DiffRow.Gap })
        assertTrue(rows.last() is DiffRow.Line)
    }

    @Test
    fun `what is said of lines near the end of a hunk comes after it`() {
        val rows = diffRows(SampleChanges.timeout, words, listOf(Mark("f", Side.New, 29, 32)))
        assertEquals(listOf(29, 30, 31, 32), lines(rows).filter { it.marked }.map { it.number })
        assertTrue(lines(rows).filter { it.marked }.all { it.kind == Kind.Added })
        val inset = rows.indexOf(DiffRow.Inset("f"))
        assertEquals("}", (rows[inset - 1] as DiffRow.Line).text)
        assertTrue(rows[inset + 1] is DiffRow.Head)
    }

    @Test
    fun `in a long hunk it comes right after the lines`() {
        val long = FileDiff("a.txt", listOf(Hunk(1, 1, null, (1..20).map { DiffLine(Kind.Context, it, it, "line $it") })))
        val rows = diffRows(long, words, listOf(Mark("f", Side.New, 3, 4)))
        assertEquals("line 4", (rows[rows.indexOf(DiffRow.Inset("f")) - 1] as DiffRow.Line).text)
    }

    @Test
    fun `lines in two hunks have it once, after the second`() {
        val rows = diffRows(SampleChanges.timeout, words, listOf(Mark("f", Side.New, 32, 48)))
        assertEquals(1, rows.count { it == DiffRow.Inset("f") })
        assertTrue(rows.indexOf(DiffRow.Inset("f")) > rows.indexOf(DiffRow.Head("Line 47, refresh")))
    }

    @Test
    fun `the old side is meant when it is said`() {
        val rows = diffRows(SampleChanges.timeout, words, listOf(Mark("f", Side.Old, 29, 30)))
        assertEquals(listOf(Kind.Removed, Kind.Removed), lines(rows).filter { it.marked }.map { it.kind })
    }

    @Test
    fun `lines that are not in the diff leave no trace`() {
        assertEquals(diffRows(SampleChanges.timeout, words), diffRows(SampleChanges.timeout, words, listOf(Mark("f", Side.New, 500, 501))))
    }

    @Test
    fun `a comment that was removed is not open in what was added`() {
        val diff = FileDiff("a.rs", hunksOf("@@ -1,2 +1,2 @@\n-/* old\n+let a\n-still */"))
        val spans = lines(diffRows(diff, words)).map { it.spans.single().token }
        assertEquals(listOf(Token.Comment, Token.Keyword, Token.Comment), spans)
    }

    @Test
    fun `a diff that is cut short says so at its end`() {
        assertTrue(diffRows(SampleChanges.timeout.copy(truncated = true), words).last() is DiffRow.Notice)
    }

    @Test
    fun `the title of a hunk names the line and the function`() {
        fun title(section: String?, new: Int = 8) = hunkTitle(Hunk(5, new, section, emptyList()), words)
        assertEquals("Line 8, startRefresh", title("startRefresh"))
        assertEquals("Line 8, startRefresh", title("export function startRefresh(token) {"))
        assertEquals("Line 8, new", title("    pub fn new(finding: Finding) -> Item {"))
        assertEquals("Line 8, main", title("int main(void)"))
        assertEquals("Line 8, [dependencies]", title("[dependencies]"))
        assertEquals("Line 8", title(null))
        assertEquals("Line 8", title("  "))
        // A deleted file has no new lines.
        assertEquals("Line 5", hunkTitle(Hunk(5, 0, null, listOf(DiffLine(Kind.Removed, 5, null, ""))), words))
    }
}
