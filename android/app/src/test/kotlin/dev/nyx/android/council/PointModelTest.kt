package dev.nyx.android.council

import androidx.lifecycle.SavedStateHandle
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilTurns
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.fake.FakeCouncilLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.SampleCouncil
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CoroutineScope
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
import org.junit.Assert.assertFalse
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
class PointModelTest {
    private val dispatcher = StandardTestDispatcher()
    private var all = (1..50L).map { CouncilTurn("d3.$it", text = "turn $it", seq = it) }
    private var fails = false
    private val asked = mutableListOf<Long?>()

    @Before
    fun before() = Dispatchers.setMain(dispatcher)

    @After
    fun after() = Dispatchers.resetMain()

    private fun model(scope: CoroutineScope): PointModel {
        val link = object : CouncilLink by FakeCouncilLink(scope, FakeLink(scope)) {
            override suspend fun turns(council: String, branch: String?, decision: String, before: Long?): Result<CouncilTurns> {
                asked += before
                if (fails) return Result.failure(IllegalStateException("No."))
                val here = all.filter { before == null || it.seq < before }
                return Result.success(CouncilTurns(here.takeLast(20), here.size > 20))
            }
        }
        return PointModel(SampleCouncil.ID, null, "", link, phoneWords(), SavedStateHandle())
    }

    private fun test(body: suspend TestScope.(PointModel) -> Unit) = runTest(dispatcher) { body(model(backgroundScope)) }

    private fun PointModel.read(scope: TestScope) {
        read()
        scope.advanceUntilIdle()
    }

    private fun PointModel.older(scope: TestScope) {
        readOlder()
        scope.advanceUntilIdle()
    }

    private val PointModel.seen get() = turns.valueOrNull().orEmpty().map { it.seq }

    @Test
    fun `pages are put before one another until there is no more`() = test { model ->
        model.read(this)
        assertEquals((31..50L).toList(), model.seen)
        model.older(this)
        model.older(this)
        assertEquals((1..50L).toList(), model.seen)
        assertFalse(model.more)
        model.older(this)
        assertEquals(listOf(null, 31L, 11L), asked)
    }

    @Test
    fun `what is new comes behind the rest, and the older ones stay`() = test { model ->
        model.read(this)
        model.older(this)
        all = all + CouncilTurn("d3.51", seq = 51)
        model.read(this)
        assertEquals((11..51L).toList(), model.seen)
        assertTrue(model.more)
    }

    @Test
    fun `there is never a hole between what was read and what is new`() = test { model ->
        model.read(this)
        all = all + (51..90L).map { CouncilTurn("d3.$it", seq = it) }
        model.read(this)
        assertEquals((71..90L).toList(), model.seen)
        assertTrue(model.more)
    }

    @Test
    fun `what was read stays when there is nothing newer`() = test { model ->
        fails = true
        model.read(this)
        assertTrue(model.turns is Loaded.Failed)
        fails = false
        model.read(this)
        fails = true
        model.read(this)
        assertEquals(20, model.seen.size)
        model.older(this)
        assertFalse(model.readsOlder)
    }

    @Test
    fun `how it was looked at last is kept for each branch, and only so many`() {
        val app = ApplicationProvider.getApplicationContext<NyxApplication>()
        val seen = CouncilSeen(app)
        val view = SampleCouncil.discussing
        assertNull(seen.last(view.id, null))
        assertEquals(emptyList<String>(), view.newsSince(null))
        seen.looked(view, 1)
        assertNull(seen.last(view.id, "b1"))
        val look = CouncilSeen(app).last(view.id, null)
        assertEquals(emptyList<String>(), view.newsSince(look))
        val later = view.copy(seq = 90, rows = view.rows.map { if (it.id == "d3") it.copy(word = "yours") else it } + view.rows[0].copy(id = "d6"))
        assertEquals(listOf("d3", "d6"), later.newsSince(look))
        for (n in 2..70L) seen.looked(view.copy(id = "cn_$n", branch = "b$n"), n)
        assertNull(seen.last(view.id, null))
        assertEquals(88L, seen.last("cn_70", "b70")?.seq)
    }
}
