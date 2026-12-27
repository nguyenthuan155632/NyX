package dev.nyx.android.link

import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.words.waitingPanes
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class FakeLinkTest {
    private fun TestScope.link() = FakeLink(this, now = { 1_800_000_000 })

    private fun TestScope.connected() = link().also {
        it.pair("K7M4PQ")
        advanceUntilIdle()
        it.acknowledgePaired()
        advanceUntilIdle()
    }

    @Test
    fun `a code leads through searching to paired to connected`() = runTest {
        val link = link()
        assertEquals(LinkState.Unpaired, link.state.value)
        link.pair("K7M4PQ")
        assertEquals(LinkState.Searching, link.state.value)
        advanceUntilIdle()
        assertEquals(LinkState.JustPaired("MacBook Pro"), link.state.value)
        link.acknowledgePaired()
        assertEquals(LinkState.Connected("MacBook Pro"), link.state.value)
        assertNull("the first snapshot takes a moment", link.workspace.value)
        advanceUntilIdle()
        assertNotNull(link.workspace.value)
    }

    @Test
    fun `three codes fail, each in its own way`() = runTest {
        val expected = mapOf(
            "000000" to Reason.NotAnswering,
            "000001" to Reason.WrongCode,
            "000002" to Reason.CodeExpired,
        )
        for ((code, reason) in expected) {
            val link = link()
            link.pair(code)
            advanceUntilIdle()
            assertEquals(LinkState.Unreachable(reason), link.state.value)
        }
    }

    @Test
    fun `cancel stops the search for good`() = runTest {
        val link = link()
        link.pair("K7M4PQ")
        link.cancel()
        advanceUntilIdle()
        assertEquals(LinkState.Unpaired, link.state.value)
    }

    @Test
    fun `an answer sets the agent to work`() = runTest {
        val link = connected()
        val asked = link.workspace.value!!.waitingPanes().single()
        link.answer(asked.pane.id, "Yes")
        advanceUntilIdle()
        assertTrue(link.workspace.value!!.waitingPanes().isEmpty())
    }

    @Test
    fun `a new tab lands in its window`() = runTest {
        val link = connected()
        link.newTab(2)
        advanceUntilIdle()
        assertEquals(listOf(2, 2), link.workspace.value!!.windows.map { it.tabs.size })
    }

    @Test
    fun `every scene can be shown, and a dropped link comes back`() = runTest {
        val link = link()
        FakeLink.Scene.entries.forEach(link::show)
        assertEquals(LinkState.Reconnecting("MacBook Pro"), link.state.value)
        assertNotNull("the last workspace stays", link.workspace.value)
        link.retry()
        advanceUntilIdle()
        assertEquals(LinkState.Connected("MacBook Pro"), link.state.value)
    }
}
