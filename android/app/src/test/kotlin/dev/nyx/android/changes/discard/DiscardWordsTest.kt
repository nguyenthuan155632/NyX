package dev.nyx.android.changes.discard

import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Discard
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class DiscardWordsTest {
    private val words = phoneWords()

    private fun file(path: String, discard: Discard = Discard.Restore) =
        ChangedFile(path, Kind.Modified, staged = false, added = 1, removed = 1, discard = discard)

    private fun Question.says() = outcome(words)

    @Test
    fun `one file is named, and it is said where it goes`() {
        val one = Question("r", listOf(file("src/a.ts")), staged = emptySet())
        assertEquals("Discard the changes to a.ts?", one.title(words))
        assertEquals(listOf("src/a.ts"), one.named(words))
        assertEquals(listOf("It goes back to the last commit."), one.says())
        assertEquals(listOf("It goes back to what is staged of it."), one.copy(staged = setOf("src/a.ts")).says())
        assertEquals(listOf("This new file is removed from the Mac."), Question("r", listOf(file("b", Discard.Remove)), emptySet()).says())
    }

    @Test
    fun `of many the first are named, and each kind is counted`() {
        val files = (1..7).map { file("f$it") } + file("new", Discard.Remove)
        val many = Question("r", files, staged = setOf("f1", "other"), left = 2)
        assertEquals("Discard the changes to 8 files?", many.title(words))
        assertEquals(listOf("f1", "f2", "f3", "f4", "and 4 more"), many.named(words))
        assertEquals("one more is as short as its name", 5, many.copy(files = files.take(5)).named(words).size)
        assertEquals(
            listOf(
                "6 files go back to the last commit.", "1 file goes back to what is staged of it.", "1 new file is removed from the Mac.",
                "2 other files stay as they are: NyX does not discard those.",
            ),
            many.says(),
        )
    }
}
