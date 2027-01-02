package dev.nyx.android.usage

import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** One question at a time, and what is left when the answer is a no. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UsageModelTest {
    private val asked = mutableListOf<Boolean>()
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
}
