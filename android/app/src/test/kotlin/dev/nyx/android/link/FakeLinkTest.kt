package dev.nyx.android.link

import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.words.waitingPanes
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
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
        assertEquals(LinkState.Searching(FakeLink.ADDRESS), link.state.value)
        advanceUntilIdle()
        assertEquals(LinkState.JustPaired("MacBook Pro"), link.state.value)
        link.acknowledgePaired()
        assertEquals(LinkState.Connected("MacBook Pro"), link.state.value)
        assertNull("the first snapshot takes a moment", link.workspace.value)
        advanceUntilIdle()
        assertNotNull(link.workspace.value)
    }

    @Test
    fun `four codes fail, each in its own way`() = runTest {
        val expected = mapOf(
            "000000" to Reason.NotAnswering,
            "000001" to Reason.WrongCode,
            "000002" to Reason.CodeExpired,
            "000003" to Reason.NoNetwork,
        )
        for ((code, reason) in expected) {
            val link = link()
            link.pair(code)
            advanceUntilIdle()
            assertEquals(reason, (link.state.value as LinkState.Unreachable).reason)
        }
    }

    @Test
    fun `a found Mac checks the code, and counts the tries`() = runTest {
        val link = link()
        for (left in listOf(3, 2, 1, 0, 0)) {
            link.pair(FakeLink.WRONG_CODE)
            advanceTimeBy(FakeLink.SEARCH_MS - FakeLink.CHECK_MS + 1)
            assertEquals(LinkState.Checking, link.state.value)
            advanceUntilIdle()
            assertEquals(LinkState.Unreachable(Reason.WrongCode, left), link.state.value)
        }
    }

    @Test
    fun `a new tab without a window opens one`() = runTest {
        val link = link()
        link.show(FakeLink.Scene.NoTabs)
        link.newTab(NyxLink.NEW_WINDOW)
        advanceUntilIdle()
        assertEquals(listOf(1), link.workspace.value!!.windows.map { it.tabs.size })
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
        link.show(FakeLink.Scene.Reconnecting)
        assertEquals(LinkState.Reconnecting("MacBook Pro", lastSeen = 1_800_000_000), link.state.value)
        assertNotNull("the last workspace stays", link.workspace.value)
        link.retry()
        advanceUntilIdle()
        assertEquals(LinkState.Connected("MacBook Pro"), link.state.value)
    }
}
