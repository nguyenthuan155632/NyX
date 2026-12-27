package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.real.ScriptedMac.Companion.LAN
import dev.nyx.android.link.real.ScriptedMac.Companion.LINK
import dev.nyx.android.link.real.ScriptedMac.Companion.TAILSCALE
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class RustLinkTest {
    private val mac = ScriptedMac()
    private val network = ScriptedNetwork(listOf(listOf(LAN)))
    private val wakes = MutableSharedFlow<Unit>()
    private val problems = mutableListOf<String>()
    private var store = MemoryStore()

    private fun TestScope.link(): RustLink {
        val link = RustLink(mac, store, network, wakes, Phone("Pixel", "0.1.0"), backgroundScope)
        backgroundScope.launch { link.problems.collect { problems += it } }
        runCurrent()
        return link
    }

    private fun TestScope.pass(ms: Long) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private fun paired(vararg addrs: String = arrayOf(LAN)) {
        mac.devices += "device 1"
        store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", addrs.toList()))
    }

    private fun TestScope.connected(): RustLink = link().also {
        pass(50)
        assertEquals(LinkState.Connected("Studio"), it.state.value)
    }

    @Test
    fun `a code pairs with the Mac on the network`() = runTest {
        val link = link()
        assertEquals(LinkState.Unpaired, link.state.value)
        link.pair("K7MPQ2")
        runCurrent()
        assertEquals(LinkState.Searching, link.state.value)
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals("Studio", store.mac())
        link.acknowledgePaired()
        runCurrent()
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertNotNull(link.workspace.value)
    }

    @Test
    fun `each way to fail has its screen`() = runTest {
        val link = link()
        link.pair("WRONG2")
        pass(3_000)
        assertEquals(LinkState.Unreachable(Reason.WrongCode), link.state.value)
        mac.code = null
        link.pair("K7MPQ2")
        pass(3_000)
        assertEquals(LinkState.Unreachable(Reason.CodeExpired), link.state.value)
        mac.addrs = emptySet()
        link.pair("K7MPQ2")
        pass(7_000)
        assertEquals(LinkState.Unreachable(Reason.NotAnswering), link.state.value)
        assertTrue(problems.isEmpty())
    }

    @Test
    fun `trying again uses the same code`() = runTest {
        mac.addrs = emptySet()
        val link = link()
        link.pair("K7MPQ2")
        pass(7_000)
        mac.addrs = setOf(LAN)
        link.retry()
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
    }

    @Test
    fun `a scanned link pairs where the Mac answers and keeps both addresses`() = runTest {
        mac.addrs = setOf(TAILSCALE)
        val link = link()
        link.pairScanned(LINK)
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals(listOf(TAILSCALE, LAN), store.lastAddresses())
    }

    @Test
    fun `a scanned text that is no link is told`() = runTest {
        val link = link()
        link.pairScanned("https://example.com")
        pass(100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertEquals(1, problems.size)
    }

    @Test
    fun `an address is dialled as it was typed`() = runTest {
        mac.addrs = setOf(TAILSCALE)
        val link = link()
        link.pairAt("my mac", "K7MPQ2")
        pass(100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertEquals(1, problems.size)
        link.pairAt("100.64.0.7", "K7MPQ2")
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
    }

    @Test
    fun `a Mac that pairs the phone after the search was cancelled is told to forget it`() = runTest {
        mac.pairMs = 5_000
        val link = link()
        link.pair("K7MPQ2")
        pass(1_000)
        link.cancel()
        runCurrent()
        assertEquals(LinkState.Unpaired, link.state.value)
        pass(10_000)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertEquals(listOf<Request>(Request.Forget), mac.requests)
        assertTrue(mac.devices.isEmpty() && mac.open.isEmpty())
        assertNull(store.mac())
    }

    @Test
    fun `the app starts where it was`() = runTest {
        paired()
        val link = link()
        assertEquals(LinkState.Reconnecting("Studio"), link.state.value)
        pass(50)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `a lost Mac is looked for with growing pauses`() = runTest {
        paired()
        network.macs = emptyList()
        val link = connected()
        mac.vanish()
        mac.connects.clear()
        runCurrent()
        assertEquals(LinkState.Reconnecting("Studio"), link.state.value)
        assertNotNull(link.workspace.value)
        pass(900)
        assertEquals(0, mac.connects.size)
        for (pause in listOf(200L, 2_050L, 5_050L, 10_050L, 10_050L)) {
            mac.connects.clear()
            pass(pause)
            assertEquals("after $pause", 1, mac.connects.size)
        }
        mac.addrs = setOf(LAN)
        link.retry()
        pass(50)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals("only one session is open", 1, mac.open.size)
    }

    @Test
    fun `every known address is tried, and the good one comes first`() = runTest {
        paired(LAN, TAILSCALE)
        mac.addrs = setOf(TAILSCALE)
        connected()
        assertEquals(listOf(LAN, TAILSCALE), mac.connects)
        assertEquals(listOf(TAILSCALE, LAN), store.lastAddresses())
    }

    @Test
    fun `a Mac with a new address is found, and another Mac is passed over`() = runTest {
        paired()
        val (moved, other) = "192.168.1.99:47600" to "192.168.1.50:47600"
        mac.stranger = other
        network.macs = listOf(listOf(other), listOf(moved))
        val link = connected()
        mac.vanish()
        mac.addrs = setOf(moved)
        pass(30_000)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals(moved, store.lastAddresses().first())
        assertTrue(mac.connects.count { it == other } <= 2)
    }

    @Test
    fun `a new network finds a dead connection out`() = runTest {
        paired()
        val link = connected()
        mac.dead = true
        wakes.emit(Unit)
        pass(4_100)
        assertEquals(LinkState.Reconnecting("Studio"), link.state.value)
        mac.dead = false
        wakes.emit(Unit)
        pass(100)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals(1, mac.open.size)
    }

    @Test
    fun `a phone that was removed on the Mac asks for a code`() = runTest {
        paired()
        val link = connected()
        mac.devices.clear()
        mac.send(Event.Closed("removed"))
        pass(1_100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertNull(link.workspace.value)
        assertNull(store.mac())
        assertEquals(1, problems.size)
    }

    @Test
    fun `unpairing tells the Mac`() = runTest {
        paired()
        val link = connected()
        link.unpair()
        runCurrent()
        assertEquals(LinkState.Unpaired, link.state.value)
        assertNull(store.mac())
        pass(100)
        assertTrue(mac.devices.isEmpty() && mac.open.isEmpty())
        assertTrue(problems.isEmpty())
    }

    @Test
    fun `unpairing works without the Mac, and says what is left to do`() = runTest {
        paired()
        val link = connected()
        mac.vanish()
        link.unpair()
        pass(100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertNull(store.mac())
        assertEquals(1, problems.size)
        pass(30_000)
        assertEquals(LinkState.Unpaired, link.state.value)
    }

    @Test
    fun `requests reach the Mac, and what it refuses is told`() = runTest {
        paired()
        val link = connected()
        link.newTab(1)
        link.answer(7, "yes")
        runCurrent()
        assertEquals(listOf(Request.Watch, Request.NewTab(1), Request.Answer(7, "yes")), mac.requests)
        mac.refusal = CoreError(CoreError.REFUSED, "there is no window 9.")
        link.newTab(9)
        runCurrent()
        assertEquals(listOf("Couldn’t open a tab: there is no window 9."), problems)
        mac.vanish()
        runCurrent()
        link.answer(7, "yes")
        runCurrent()
        assertEquals("Couldn’t send the answer: the connection was lost.", problems.last())
    }
}
