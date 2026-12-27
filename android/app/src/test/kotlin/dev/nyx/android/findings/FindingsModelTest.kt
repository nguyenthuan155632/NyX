package dev.nyx.android.findings

import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.R
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeFindingsLink.Scene
import dev.nyx.android.link.fake.SampleFindings
import dev.nyx.android.link.real.NotDone
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Words
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class FindingsModelTest {
    private val dispatcher = StandardTestDispatcher()
    private var hasRepairs = true
    private lateinit var fake: FakeFindingsLink

    @Before
    fun main() = Dispatchers.setMain(dispatcher)

    @After
    fun reset() = Dispatchers.resetMain()

    private fun test(body: suspend TestScope.(FindingsModel) -> Unit) = runTest(dispatcher) {
        fake = FakeFindingsLink(backgroundScope) { 0 }
        val model = FindingsModel(
            object : FindingsLink by fake {
                override suspend fun repairDiff(finding: String): Result<FileDiff> =
                    if (hasRepairs) fake.repairDiff(finding) else Result.failure(Exception("The Mac does not know what it changed."))
            },
        )
        fake.show(Scene.Repaired)
        testScheduler.advanceTimeBy(1_000)
        body(model)
    }

    private fun TestScope.open(model: FindingsModel, id: String) {
        model.open(model.listed.first { it.id == id })
        testScheduler.advanceTimeBy(1_000)
    }

    @Test
    fun `the open finding is open again when the system ended the app`() = runTest(dispatcher) {
        val saved = SavedStateHandle()
        fun model(keeps: SavedStateHandle) = FindingsModel(FakeFindingsLink(backgroundScope) { 0 }, keeps).also { testScheduler.advanceTimeBy(1_000) }
        val first = model(saved)
        val finding = first.listed.first()
        first.open(finding)
        val again = model(SavedStateHandle(mapOf("open" to saved.get<String>("open"))))
        assertEquals(finding.id, again.open?.id)
        assertTrue(again.lines is Loaded.Ready)
        first.close()
        assertNull(model(SavedStateHandle(mapOf("open" to saved.get<String>("open")))).open)
    }

    @Test
    fun `what a repair changed is there to be shown`() = test { model ->
        open(model, SampleFindings.TWICE)
        assertNotNull(model.repair)
        assertFalse(model.showsRepair)
        model.showRepair()
        assertTrue(model.showsRepair)
        model.close()
        assertFalse(model.showsRepair)
        open(model, SampleFindings.CARD)
        assertNull("of another finding", model.repair)
    }

    @Test
    fun `what was written for an agent is there again when it did not get to one`() = runTest(dispatcher) {
        var works = false
        val fake = FakeFindingsLink(backgroundScope) { 0 }
        val model = FindingsModel(object : FindingsLink by fake {
            override suspend fun askReview(pane: Long?, note: String?): Result<Unit> = if (works) Result.success(Unit) else Result.failure(Exception("No."))
        })
        fun send(note: String) {
            model.send(checkNotNull(model.asking), SampleFindings.agents.first(), note)
            model.stopAsking()
            testScheduler.advanceTimeBy(2_000)
        }
        model.askReview()
        assertEquals("", model.asking?.note)
        send("look at the locks")
        model.askReview()
        assertEquals("look at the locks", model.asking?.note)
        works = true
        send("look at the locks")
        model.askReview()
        assertEquals("", model.asking?.note)
    }

    @Test
    fun `a request that got no answer may have arrived, and one that was refused has not`() = runTest(dispatcher) {
        val numbers = object : Words {
            override fun text(id: Int, vararg values: Any) = "$id"
            override fun plural(id: Int, count: Int, vararg values: Any) = "$id"
            override fun list(id: Int) = emptyList<String>()
        }
        var failure = NotDone("Couldn’t ask.", unsure = true)
        val fake = FakeFindingsLink(backgroundScope) { 0 }
        val model = FindingsModel(object : FindingsLink by fake {
            override suspend fun askReview(pane: Long?, note: String?): Result<Unit> = Result.failure(failure)
            override suspend fun reviewAgain(finding: String): Result<Unit> = Result.failure(failure)
            override suspend fun continueReview(review: String): Result<Unit> = Result.failure(failure)
        })
        testScheduler.advanceTimeBy(1_000)
        fun said(): String {
            model.askReview()
            model.send(checkNotNull(model.asking), SampleFindings.agents.first(), "")
            testScheduler.advanceTimeBy(2_000)
            return checkNotNull(model.note).text(numbers)
        }
        assertEquals("Couldn’t ask. ${R.string.agent_may_have_it}", said())
        for (ask in listOf({ model.reviewAgain(model.listed.first()) }, { model.continueReview(checkNotNull(model.reviews.valueOrNull()).first()) })) {
            model.note = null
            ask()
            testScheduler.advanceTimeBy(2_000)
            assertEquals("Couldn’t ask. ${R.string.agent_may_have_it}", model.note?.text(numbers))
        }
        failure = NotDone("Couldn’t ask.")
        assertEquals("Couldn’t ask.", said())
    }

    @Test
    fun `a second request while the first has no answer is not dropped without a word`() = runTest(dispatcher) {
        val sent = mutableListOf<String?>()
        val fake = FakeFindingsLink(backgroundScope) { 0 }
        val model = FindingsModel(object : FindingsLink by fake {
            override suspend fun askReview(pane: Long?, note: String?): Result<Unit> {
                delay(10_000)
                sent += note
                return Result.success(Unit)
            }
        })
        fun send(note: String) {
            model.askReview()
            model.send(checkNotNull(model.asking), SampleFindings.agents.first(), note)
            model.stopAsking()
            testScheduler.advanceTimeBy(1_000)
        }
        send("look at the locks")
        assertNull(model.note)
        send("and at the queue")
        assertTrue("it says so", model.note != null)
        testScheduler.advanceTimeBy(12_000)
        assertEquals(listOf<String?>("look at the locks"), sent)
        model.askReview()
        assertEquals("and at the queue", model.asking?.note)
    }

    @Test
    fun `who can be asked is up to date while the question is put together`() = test { model ->
        model.askReview()
        assertEquals(SampleFindings.agents, model.asking?.agents)
        fake.agents.value = SampleFindings.agents.drop(1)
        testScheduler.advanceTimeBy(1_000)
        assertEquals(SampleFindings.agents.drop(1), model.asking?.agents)
        model.stopAsking()
        fake.agents.value = SampleFindings.agents
        testScheduler.advanceTimeBy(1_000)
        assertNull("it does not open by itself", model.asking)
    }

    @Test
    fun `a Mac that cannot tell what a repair changed gets no button for it`() = test { model ->
        hasRepairs = false
        open(model, SampleFindings.TWICE)
        assertEquals(Standing.Repaired, model.open?.standing)
        assertEquals(listOf(FindingAction.Reopen), actionsOf(checkNotNull(model.open), repair = model.repair != null))
        model.showRepair()
        assertFalse(model.showsRepair)
        assertNull("nothing is said about it", model.note)
    }

    @Test
    fun `two quick taps ask for one more look`() = runTest(dispatcher) {
        var asked = 0
        fake = FakeFindingsLink(backgroundScope) { 0 }
        val model = FindingsModel(object : FindingsLink by fake {
            override suspend fun reviewAgain(finding: String): Result<Unit> = Result.success(Unit).also { asked++ }
        })
        testScheduler.advanceTimeBy(1_000)
        repeat(2) {
            model.reviewAgain(model.listed.first())
            testScheduler.advanceTimeBy(100)
        }
        assertEquals(1, asked)
    }
}
