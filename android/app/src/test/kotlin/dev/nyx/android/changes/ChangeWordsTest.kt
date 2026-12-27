package dev.nyx.android.changes

import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.words.phoneWords
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ChangeWordsTest {
    private val words = phoneWords()
    private fun file(path: String, staged: Boolean, kind: Kind = Kind.Modified) = ChangedFile(path, kind, staged, 1, 1)

    @Test
    fun `files are grouped in the order of git`() {
        val groups = fileGroups(SampleChanges.apiServer)
        assertEquals(listOf("timeout.ts", "session.ts"), groups.staged.map { it.name })
        assertEquals(listOf("timeout.test.ts", "clock.ts", "legacy.ts"), groups.unstaged.map { it.name })
        assertEquals(5, groups.all.size)
    }

    @Test
    fun `a conflict comes first`() {
        val status = GitStatus(listOf(file("a", false), file("b", false, Kind.Conflicted), file("c", false)))
        assertEquals(listOf("a", "c"), fileGroups(status).stageable.map { it.path })
        assertEquals(listOf("b", "a", "c"), fileGroups(status).unstaged.map { it.path })
    }

    @Test
    fun `an open file is followed to the other group`() {
        val groups = fileGroups(GitStatus(listOf(file("a", true), file("b", true), file("b", false))))
        assertEquals(FileKey("a", true), groups.follow(FileKey("a", false)))
        assertEquals(FileKey("b", false), groups.follow(FileKey("b", false)))
        assertNull(groups.follow(FileKey("gone", false)))
    }

    @Test
    fun `a path is a name and a folder`() {
        assertEquals("src/auth/" to "timeout.ts", file("src/auth/timeout.ts", true).let { it.folder to it.name })
        assertEquals("" to "README.md", file("README.md", true).let { it.folder to it.name })
        // An untracked folder comes as one entry.
        assertEquals("a/" to "b", file("a/b/", false).let { it.folder to it.name })
    }

    @Test
    fun `what is committed in words`() {
        val staged = fileGroups(SampleChanges.apiServer).staged
        val repo = SampleChanges.repos.first()
        assertEquals("On fix/login-timeout, 2 files, 16 added and 7 removed", commitContent(repo, staged, words))
        assertEquals("On a detached HEAD, 1 file, 12 added and 4 removed", commitContent(repo.copy(branch = null), staged.take(1), words))
        val picture = ChangedFile("card.png", Kind.Added, staged = true, added = 0, removed = 0)
        assertEquals("On fix/login-timeout, 1 file", commitContent(repo, listOf(picture), words))
        assertEquals("On fix/login-timeout, 1 file, 3 added", commitContent(repo, listOf(picture.copy(added = 3)), words))
        assertEquals("On fix/login-timeout, 1 file, 3 removed", commitContent(repo, listOf(picture.copy(removed = 3)), words))
        assertEquals("Commit 1 file", commitLabel(1, words))
        assertEquals("Stage a file to commit", commitLabel(0, words))
    }

    @Test
    fun `offline says when it was read`() {
        assertEquals("Mac offline. This is how it was at 14:32.", offlineText(1_799_937_120, words, hours24 = true, ZoneId.of("UTC")))
        assertEquals("Mac offline. This is how it was at 2:32 PM.", offlineText(1_799_937_120, words, hours24 = false, ZoneId.of("UTC")))
        assertEquals("Mac offline", offlineText(null, words, hours24 = true))
    }
}
