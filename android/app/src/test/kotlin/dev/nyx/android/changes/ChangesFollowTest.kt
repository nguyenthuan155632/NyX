package dev.nyx.android.changes

import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Repo
import dev.nyx.android.link.fake.FakeGitLink
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

/** How the model follows a Mac on which other things change the repositories too. */
@OptIn(ExperimentalCoroutinesApi::class)
class ChangesFollowTest {
    private val dispatcher = StandardTestDispatcher()
    private val one = Repo("/one", "one", "~", "main")
    private val two = Repo("/two", "two", "~", "main")
    private val repos = MutableStateFlow(listOf(one, two))
    private val statuses = listOf(one, two).associate { it.id to MutableStateFlow(files(staged = true)) }

    private fun files(staged: Boolean): Loaded<GitStatus> =
        Loaded.Ready(GitStatus(listOf(ChangedFile("a.txt", ChangedFile.Kind.Modified, staged, 1, 1))), readAt = 0)

    @Before
    fun main() = Dispatchers.setMain(dispatcher)

    @After
    fun reset() = Dispatchers.resetMain()

    private fun test(body: suspend TestScope.(ChangesModel) -> Unit) = runTest(dispatcher) {
        val model = ChangesModel(
            object : GitLink by FakeGitLink(backgroundScope) {
                override val repos = this@ChangesFollowTest.repos
                override fun status(repo: String): StateFlow<Loaded<GitStatus>> = statuses.getValue(repo)
                override suspend fun writeMessage(repo: String): Result<String> {
                    delay(1_000)
                    return Result.failure(Exception("The agent stopped without a message."))
                }
                override suspend fun commit(repo: String, message: String) =
                    Result.failure<Nothing>(GitRefused(GitRefusal("pre-commit", "No.")))
            },
            SavedStateHandle(),
        )
        runCurrent()
        body(model)
    }

    @Test
    fun `the first repository stays the one that is shown when the others change places`() = test { model ->
        assertEquals(one, model.repo)
        repos.value = listOf(two, one)
        runCurrent()
        assertEquals(one, model.repo)
        model.choose(two.id)
        repos.value = listOf(one)
        runCurrent()
        assertEquals(one, model.repo)
        repos.value = listOf(two, one)
        runCurrent()
        assertEquals("the chosen one is back", two, model.repo)
    }

    @Test
    fun `the words of a refused commit go when nothing is staged any more`() = test { model ->
        model.type("Say it")
        model.commit()
        runCurrent()
        assertNotNull(model.refusal)
        statuses.getValue(one.id).value = files(staged = false)
        runCurrent()
        assertNull(model.refusal)
    }

    @Test
    fun `an agent that writes the message is named until it is done, and then why there is none`() = test { model ->
        repos.value = listOf(one.copy(agent = "claude"), two)
        runCurrent()
        model.writeMessage()
        // It has something to do now, so the Mac does not offer it.
        repos.value = listOf(one, two)
        runCurrent()
        assertEquals("claude", model.writer)
        advanceTimeBy(1_100)
        assertNull(model.writer)
        assertNotNull(model.note)
        model.type("M")
        assertNull("it is written by hand now", model.note)
    }

    @Test
    fun `nothing is read while the page is not on the screen`() = test { model ->
        fun readers() = repos.subscriptionCount.value to statuses.getValue(one.id).subscriptionCount.value
        assertEquals(1 to 1, readers())
        model.shown.turn(false)
        runCurrent()
        assertEquals(0 to 0, readers())
        assertEquals("what was read stays", 1, model.groups.staged.size)
        statuses.getValue(one.id).value = files(staged = false)
        model.shown.turn(true)
        runCurrent()
        assertEquals(1 to 1, readers())
        assertEquals(1, model.groups.unstaged.size)
    }
}
