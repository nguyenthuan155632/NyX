package dev.nyx.android.usage

import androidx.compose.runtime.snapshots.Snapshot
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val HERE = 1_800_000_000L
private const val HOUR = 3_600L

/** One question at a time, and what is left when the answer is a no. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UsageModelTest {
    private val asked = mutableListOf<Boolean>()
    private var ticks = 0L
    private var answer = CompletableDeferred<Result<Usage>>()
    private val model = UsageModel(
        {
            object : UsageLink {
                override suspend fun usage(fresh: Boolean): Result<Usage> {
                    asked += fresh
                    return answer.await()
                }
            }
        },
        phoneWords(),
        now = { HERE },
        ticks = { ticks },
    )

    private fun answers(result: Result<Usage>) {
        val waiting = answer
        answer = CompletableDeferred()
        waiting.complete(result)
    }

    private val refusal = Result.failure<Usage>(IllegalStateException("NyX is busy."))

    @Test
    fun `a second press while it asks is not heard`() {
        model.refresh()
        model.refresh()
        model.read()
        assertTrue(model.busy)
        assertEquals(listOf(true), asked)
        answers(Result.success(Usage()))
        assertFalse(model.busy)
        assertEquals(Loaded.Ready(Usage()), model.usage)
        model.refresh()
        assertEquals(listOf(true, true), asked)
    }

    @Test
    fun `what was read stays when there is nothing newer`() {
        model.read()
        answers(Result.success(Usage()))
        model.refresh()
        answers(refusal)
        assertEquals(Loaded.Ready(Usage()) to "NyX is busy.", model.usage to model.refused)
        model.refresh()
        assertNull(model.refused)
    }

    @Test
    fun `it is asked again when the Mac is back`() {
        model.read()
        model.lost()
        assertFalse(model.busy)
        answers(Result.success(Usage()))
        assertEquals("nobody waits for that one any more", Loaded.Loading, model.usage)
        model.read()
        assertTrue(model.busy)
        answers(refusal)
        assertEquals(Loaded.Failed("NyX is busy."), model.usage)
        model.readAgain()
        assertEquals(Loaded.Loading, model.usage)
        assertEquals(listOf(false, false, false), asked)
    }

    private fun told(resetsAt: Long?, now: Long? = null) =
        Usage(listOf(ProgramUsage("claude", listOf(UsageWindow(300, 88, resetsAt)))), now)

    @Test
    fun `times are by the clock of the Mac, when it says what that shows`() {
        model.read()
        // The phone is three hours ahead.
        val told = told(HERE - 2 * HOUR, HERE - 3 * HOUR)
        answers(Result.success(told))
        assertEquals(-3 * HOUR, model.ahead)
        assertEquals(Loaded.Ready(told), model.usage)
        assertFalse(model.isOutdated(HERE + HOUR - 1))
        assertTrue(model.isOutdated(HERE + HOUR))
    }

    @Test
    fun `from an older Mac a window that is past keeps its percentage, without the time`() {
        model.read()
        answers(Result.success(told(HERE - 2 * HOUR)))
        assertEquals(0L, model.ahead)
        assertEquals(Loaded.Ready(told(null)), model.usage)
        assertTrue("something newer may have that time", model.isOutdated(HERE))
        model.read()
        answers(Result.success(told(HERE + 1)))
        assertEquals(Loaded.Ready(told(HERE + 1)), model.usage)
        assertFalse(model.isOutdated(HERE))
        assertTrue(model.isOutdated(HERE + 1))
    }

    @Test
    fun `it goes on asking, a minute after each question and never during one`() = runTest(UnconfinedTestDispatcher()) {
        fun passes(millis: Long) {
            Snapshot.sendApplyNotifications()
            ticks += millis
            advanceTimeBy(millis)
            runCurrent()
        }
        model.refresh()
        val going = launch { model.keepReading() }
        passes(200_000)
        assertEquals("one is on its way", listOf(true), asked)
        answers(Result.success(Usage()))
        passes(1)
        assertEquals(listOf(true, false), asked)
        answers(Result.success(Usage()))
        passes(59_000)
        assertEquals(2, asked.size)
        passes(1_001)
        assertEquals(listOf(true, false, false), asked)
        going.cancel()
        answers(Result.success(Usage()))
        passes(200_000)
        assertEquals(3, asked.size)
    }
}
