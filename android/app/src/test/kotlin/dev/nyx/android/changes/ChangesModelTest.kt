package dev.nyx.android.changes

import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ChangesModelTest {
    private val words = phoneWords()
    private val dispatcher = StandardTestDispatcher()
    private var away = false

    @Before
    fun main() = Dispatchers.setMain(dispatcher)

    @After
    fun reset() = Dispatchers.resetMain()

    private fun test(body: suspend TestScope.(ChangesModel) -> Unit) = runTest(dispatcher) {
        val fake = FakeGitLink(backgroundScope) { 0 }
        val link = object : GitLink by fake {
            override suspend fun diff(repo: String, path: String, staged: Boolean): Result<FileDiff> =
                if (away) Result.failure(Exception("The Mac is away.")) else fake.diff(repo, path, staged)
        }
        val model = ChangesModel(link)
        settle()
        body(model)
    }

    /** What runs in the background scope counts as idle, so the time is moved by hand. */
    private fun TestScope.settle() {
        testScheduler.advanceTimeBy(5_000)
        advanceUntilIdle()
    }

    private fun ChangesModel.staged() = groups.staged.map { it.name }

    @Test
    fun `staging moves a file and the open diff follows it`() = test { model ->
        val file = model.groups.unstaged.first()
        model.open(file.key)
        settle()
        model.move(listOf(file))
        settle()
        assertEquals(listOf("timeout.ts", "session.ts", "timeout.test.ts"), model.staged())
        assertEquals(FileKey(file.path, true), model.open)
        assertTrue(model.diff is Loaded.Ready)

        model.move(model.groups.staged)
        settle()
        assertEquals(emptyList<String>(), model.staged())
    }

    @Test
    fun `a commit empties what is staged and forgets the message`() = test { model ->
        model.open(model.groups.staged.first().key)
        model.type(SampleChanges.message)
        model.commit()
        assertTrue(model.committing)
        settle()
        assertEquals(emptyList<String>(), model.staged())
        assertEquals("", model.message)
        assertEquals("Committed 2 files as 4f2a91c", model.note?.text(words))
        assertNull(model.open)
    }

    @Test
    fun `a refused commit keeps everything, and can be tried again`() = test { model ->
        model.type("Please refuse this")
        model.commit()
        settle()
        assertEquals(SampleChanges.refusal, model.refusal)
        assertEquals(2, model.staged().size)
        assertEquals("Please refuse this", model.message)

        model.type("Take this")
        model.commit()
        settle()
        assertNull(model.refusal)
        assertEquals(0, model.staged().size)
    }

    @Test
    fun `an empty message is not sent`() = test { model ->
        model.type("  \n ")
        model.commit()
        settle()
        assertEquals(2, model.staged().size)
        assertNull(model.note)
    }

    @Test
    fun `each repository has its own message`() = test { model ->
        model.type("For the server")
        model.choose(SampleChanges.WEB)
        settle()
        assertEquals("", model.message)
        assertEquals("form.tsx", model.groups.unstaged.first().name)
        model.choose(SampleChanges.API)
        settle()
        assertEquals("For the server", model.message)
    }

    @Test
    fun `an agent's message does not replace what was typed meanwhile`() = test { model ->
        model.writeMessage()
        model.type("Mine")
        settle()
        assertEquals("Mine", model.message)
        model.type("")
        model.writeMessage()
        settle()
        assertEquals(SampleChanges.message, model.message)
    }

    @Test
    fun `a diff that was read can be read again without the Mac`() = test { model ->
        val (first, second) = model.groups.staged.map { it.key }
        model.open(first)
        settle()
        away = true
        model.close()
        model.open(second)
        settle()
        assertEquals(Loaded.Failed("The Mac is away."), model.diff)
        model.open(first)
        settle()
        assertNotNull((model.diff as? Loaded.Ready)?.value)
    }

    @Test
    fun `what was typed and the chosen repository are there again after the process was gone`() = runTest(dispatcher) {
        val link = FakeGitLink(backgroundScope) { 0 }
        val saved = SavedStateHandle()
        val before = ChangesModel(link, saved)
        settle()
        val other = before.repos.last()
        before.choose(other.id)
        before.type("Fix the clock")
        settle()

        val after = ChangesModel(link, SavedStateHandle(saved.keys().associateWith { saved.get<Any?>(it) }))
        settle()
        assertEquals(other.id, after.repo?.id)
        assertEquals("Fix the clock", after.message)
    }

    @Test
    fun `two quick taps ask an agent once to mend a commit`() = runTest(dispatcher) {
        var asked = 0
        val fake = FakeGitLink(backgroundScope) { 0 }
        val model = ChangesModel(object : GitLink by fake {
            override suspend fun askToMend(repo: String, refusal: GitRefusal): Result<Unit> = Result.success(Unit).also { asked++ }
        })
        settle()
        model.type("Please refuse this")
        model.commit()
        settle()
        repeat(2) {
            model.askToMend()
            testScheduler.advanceTimeBy(100)
        }
        settle()
        assertEquals(1, asked)
        model.askToMend()
        settle()
        assertEquals("later it can be asked again", 2, asked)
    }
}
