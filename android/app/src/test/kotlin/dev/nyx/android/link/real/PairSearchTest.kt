package dev.nyx.android.link.real

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PairSearchTest {
    private val tried = mutableListOf<List<String>>()
    private val outcomes = mutableMapOf<String, String?>()

    private suspend fun search(candidates: Flow<Candidate>) = searchMac(candidates, windowMs = 6_000, graceMs = 1_500) {
        tried += it
        outcomes.getOrDefault(it.first(), CoreError.NOT_ANSWERING)?.let { kind -> CoreError(kind) }
    }

    private fun after(vararg candidates: Pair<Long, Candidate>) = flow {
        for ((ms, candidate) in candidates) {
            delay(ms)
            emit(candidate)
        }
        delay(Long.MAX_VALUE)
    }

    private fun mac(vararg addrs: String) = Candidate(addrs.toList())

    private fun TestScope.took(ms: Long) = assertEquals(ms, currentTime)

    @Test
    fun `the first Mac that takes the code ends the search`() = runTest {
        outcomes["a"] = null
        assertNull(search(after(300L to mac("a", "b"), 100L to mac("c"))))
        assertEquals(listOf(listOf("a", "b")), tried)
        took(300)
    }

    @Test
    fun `nothing found is told when the time is up`() = runTest {
        assertEquals(CoreError.NOT_ANSWERING, search(after())?.kind)
        took(6_000)
    }

    @Test
    fun `an address that was given is the only one`() = runTest {
        assertEquals(CoreError.NOT_ANSWERING, search(flowOf(mac("a")))?.kind)
        took(0)
    }

    @Test
    fun `another Mac may still take the code after one turned it down`() = runTest {
        outcomes["a"] = CoreError.PAIRING_NOT_OPEN
        outcomes["b"] = null
        assertNull(search(after(300L to mac("a"), 1_000L to mac("b"))))
        took(1_300)
    }

    @Test
    fun `a code that was turned down does not wait for all the time`() = runTest {
        outcomes["a"] = CoreError.WRONG_CODE
        assertEquals(CoreError.WRONG_CODE, search(after(300L to mac("a")))?.kind)
        took(1_800)
    }

    @Test
    fun `no Mac gets a wrong code twice`() = runTest {
        outcomes["a"] = CoreError.WRONG_CODE
        val again = after(0L to mac("a"), 0L to mac("a"), 0L to Candidate(listOf("tailscale"), guess = true))
        assertEquals(CoreError.WRONG_CODE, search(again)?.kind)
        assertEquals(listOf(listOf("a")), tried)
    }

    @Test
    fun `the error that says most is kept`() {
        val kinds = listOf(CoreError.NOT_ANSWERING, CoreError.PAIRING_NOT_OPEN, CoreError.VERSION, CoreError.WRONG_CODE)
        for (a in kinds) for (b in kinds) {
            val more = moreTelling(CoreError(a), CoreError(b)).kind
            assertEquals(kinds[maxOf(kinds.indexOf(a), kinds.indexOf(b))], more)
        }
    }
}
