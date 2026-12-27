package dev.nyx.android.changes

import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.R
import dev.nyx.android.changes.discard.Discarding
import dev.nyx.android.changes.discard.outcome
import dev.nyx.android.changes.discard.Trouble
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.CommitDone
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Unheard
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.link.real.NotDone
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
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

    /** What becomes of an undo whose answer is lost: null while none is. */
    private var undoes: Boolean? = null
    private lateinit var mac: FakeGitLink
    private val asked = mutableListOf<Pair<String, List<String>>>()

    @Before
    fun main() = Dispatchers.setMain(dispatcher)

    @After
    fun reset() = Dispatchers.resetMain()

    private fun test(body: suspend TestScope.(ChangesModel) -> Unit) = runTest(dispatcher) {
        val fake = FakeGitLink(backgroundScope) { 0 }.also { mac = it }
        val link = object : GitLink by fake {
            override suspend fun diff(repo: String, path: String, staged: Boolean): Result<FileDiff> =
                if (away) Result.failure(Exception("The Mac is away.")) else fake.diff(repo, path, staged)

            override suspend fun discard(repo: String, paths: List<String>) = fake.discard(repo, paths).also { asked += repo to paths }

            override suspend fun undoDiscard(repo: String, undo: String): Result<Unit> {
                if (undoes != false) fake.undoDiscard(repo, undo).also { if (undoes == null) return it }
                return Result.failure(Unheard("The connection was lost."))
            }
        }
        val model = ChangesModel(link, SavedStateHandle())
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
    fun `the open file is open again when the system ended the app`() = runTest(dispatcher) {
        val saved = SavedStateHandle()
        fun model(keeps: SavedStateHandle) = ChangesModel(FakeGitLink(backgroundScope, { 0 }), keeps).also { settle() }
        val file = model(saved).run { groups.unstaged.first().also { open(it.key) } }
        fun kept() = SavedStateHandle(saved.keys().associateWith { saved.get<Any>(it) })
        val again = model(kept())
        assertEquals(file.key, again.open)
        assertTrue(again.diff is Loaded.Ready)
        again.close()
        val filled = SavedStateHandle()
        model(filled).fill(file.key)
        assertNull("nobody chose it", model(SavedStateHandle(filled.keys().associateWith { filled.get<Any>(it) })).open)
    }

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

    private fun ChangesModel.unstaged() = groups.unstaged.map { it.name }

    @Test
    fun `nothing is discarded before the person says yes, and it can be taken back once`() = test { model ->
        val before = model.unstaged()
        val file = model.groups.unstaged.first()
        model.discarding.ask(file)
        settle()
        assertEquals(before, model.unstaged())
        val question = model.discarding.question!!
        assertEquals(listOf(file), question.files)
        model.discarding.discard(question)
        model.discarding.discard(question)
        assertNull(model.discarding.question)
        settle()
        assertEquals(before - file.name, model.unstaged())
        assertNull("the second yes is not sent", model.discarding.trouble)
        assertEquals(1, model.discarding.last?.done?.discarded)

        model.undoDiscard()
        settle()
        assertEquals(before.toSet(), model.unstaged().toSet())
        assertEquals("1 file is back as it was", model.note?.text(words))
        assertNull(model.discarding.last)
    }

    @Test
    fun `an undo without an answer is offered again only while the files are not back`() = test { model ->
        val before = model.unstaged().toSet()
        model.discarding.ask(model.groups.unstaged.first())
        model.discarding.discard(model.discarding.question!!)
        settle()
        undoes = false
        model.undoDiscard()
        settle()
        assertEquals(true, model.discarding.trouble?.unheard)
        assertNotNull("it was not done", model.discarding.last)
        undoes = true
        model.undoDiscard()
        settle()
        assertEquals(before, model.unstaged().toSet())
        assertNull("it was done", model.discarding.last)
    }

    @Test
    fun `the question follows the files, and what is refused is said as the Mac says it`() = test { model ->
        model.discarding.askAll()
        val question = model.discarding.question!!
        assertEquals(3, question.files.size)
        model.move(listOf(question.files.first()))
        settle()
        assertNull("something else was done", model.discarding.question)

        model.discarding.discard(question)
        settle()
        assertEquals(Trouble(SampleChanges.API, "test/timeout.test.ts has no changes to discard", undo = false, unheard = false), model.discarding.trouble)
        assertNull(model.discarding.last)
    }

    @Test
    fun `a file that left the list while it was asked about is not asked about when it is back`() = test { model ->
        val file = model.groups.unstaged.first()
        model.discarding.ask(file)
        val elsewhere = mac.discard(SampleChanges.API, listOf(file.path)).getOrThrow()
        settle()
        assertNull(model.discarding.question)
        mac.undoDiscard(SampleChanges.API, elsewhere.undo)
        settle()
        assertTrue(file.name in model.unstaged())
        assertNull("nobody asked again", model.discarding.question)

        model.discarding.askAll()
        val all = model.discarding.question!!.files
        val again = mac.discard(SampleChanges.API, listOf(file.path)).getOrThrow()
        settle()
        assertEquals(all.size - 1, model.discarding.question!!.files.size)
        mac.undoDiscard(SampleChanges.API, again.undo)
        settle()
        assertEquals("what came since is not a part of it", all.size - 1, model.discarding.question!!.files.size)
    }

    @Test
    fun `a question does not come back after the files could not be read for a while`() = runTest(dispatcher) {
        val files = GitStatus(SampleChanges.apiServer.files.map { it.copy(discard = ChangedFile.Discard.Restore.takeUnless { _ -> it.staged }) })
        val status = MutableStateFlow<Loaded<GitStatus>>(Loaded.Ready(files))
        val model = ChangesModel(object : GitLink by FakeGitLink(backgroundScope, { 0 }) {
            override fun status(repo: String) = status
        }, SavedStateHandle())
        settle()
        for (without in listOf(Loaded.Failed("the disk is gone"), Loaded.Loading)) {
            model.discarding.ask(model.groups.unstaged.first())
            assertNotNull(model.discarding.question)
            status.value = without
            settle()
            assertNull(model.discarding.question)
            status.value = Loaded.Ready(files)
            settle()
            assertNull("nobody asked again", model.discarding.question)
        }
    }

    @Test
    fun `a yes is for the repository it was asked about, and a second question does not take the place of the first`() = test { model ->
        val (first, second) = model.groups.unstaged
        model.discarding.ask(first)
        model.discarding.ask(second)
        val question = model.discarding.question!!
        assertEquals(listOf(first), question.files)
        // The sheet slides away while the repository changes.
        model.choose(SampleChanges.WEB)
        model.discarding.discard(question)
        settle()
        assertEquals(emptyList<Any>(), asked)
        assertNull(model.discarding.last)

        model.choose(SampleChanges.API)
        settle()
        model.discarding.ask(first)
        model.discarding.discard(model.discarding.question!!)
        settle()
        assertEquals(listOf(SampleChanges.API to listOf(first.path)), asked)
    }

    @Test
    fun `more than can be discarded at once are not taken for all`() = runTest(dispatcher) {
        val files = List(Discarding.MOST + 7) { ChangedFile("f$it", ChangedFile.Kind.Modified, false, 1, 0, discard = ChangedFile.Discard.Restore) }
        val model = ChangesModel(object : GitLink by FakeGitLink(backgroundScope, { 0 }) {
            override fun status(repo: String) = MutableStateFlow(Loaded.Ready(GitStatus(files)))
        }, SavedStateHandle())
        settle()
        model.discarding.askAll()
        val question = model.discarding.question!!
        assertEquals(Discarding.MOST to 7, question.files.size to question.later)
        assertEquals("7 more files stay for now: NyX discards 1,000 at once.", question.outcome(words).last())
        model.discarding.leaveIt()
        model.discarding.ask(files.first())
        assertEquals(0, model.discarding.question!!.later)
    }

    @Test
    fun `a file that only filled the room beside the list goes with that room`() = test { model ->
        val (first, second) = model.groups.unstaged
        model.fill(first.key)
        settle()
        model.move(listOf(first))
        settle()
        model.narrow()
        assertNull(model.open)
        model.fill(second.key)
        model.open(second.key)
        model.narrow()
        assertEquals("the person chose it", second.key, model.open)
    }

    @Test
    fun `a file that is told twice is there once`() {
        val file = SampleChanges.apiServer.files.first()
        assertEquals(1, fileGroups(SampleChanges.apiServer.copy(files = listOf(file, file))).all.size)
    }

    @Test
    fun `the way back goes with the next change and with another repository`() = test { model ->
        fun discardOne() {
            model.discarding.ask(model.groups.unstaged.first())
            model.discarding.discard(model.discarding.question!!)
            settle()
            assertNotNull(model.discarding.last)
        }
        discardOne()
        model.move(listOf(model.groups.unstaged.first()))
        assertNull(model.discarding.last)
        settle()
        discardOne()
        model.choose(SampleChanges.WEB)
        settle()
        assertNull(model.discarding.last)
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
    fun `what is typed while git commits is still there after it`() = test { model ->
        model.type(SampleChanges.message)
        model.commit()
        model.type("For the next one")
        settle()
        assertEquals(emptyList<String>(), model.staged())
        assertEquals("For the next one", model.message)
    }

    @Test
    fun `a commit that got no answer may have been made, and its message stays`() = runTest(dispatcher) {
        val fake = FakeGitLink(backgroundScope) { 0 }
        val model = ChangesModel(object : GitLink by fake {
            override suspend fun commit(repo: String, message: String) = Result.failure<CommitDone>(NotDone("Couldn’t commit.", unsure = true))
        }, SavedStateHandle())
        settle()
        model.type("Fix the clock")
        model.commit()
        settle()
        assertEquals("Couldn’t commit. ${words.text(R.string.changes_may_be_committed)}", model.note?.text(words))
        assertEquals("Fix the clock", model.message)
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
        }, SavedStateHandle())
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
