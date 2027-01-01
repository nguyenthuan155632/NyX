package dev.nyx.android.link.real

import dev.nyx.android.link.Layout
import dev.nyx.android.link.LinkReading
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.MacInfo
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Run
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.fake.changePane
import dev.nyx.android.link.pane
import dev.nyx.android.link.real.ScriptedMac.Companion.LAN_LINK
import dev.nyx.android.link.real.ScriptedMac.Companion.LINK
import dev.nyx.android.link.real.ScriptedMac.Companion.NAME
import dev.nyx.android.link.real.ScriptedMac.Companion.TAILSCALE
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class RustLinkTest {
    private val mac = ScriptedMac()
    private val network = ScriptedNetwork()
    private val wakes = MutableSharedFlow<Unit>()
    private val problems = mutableListOf<String>()
    private var store = MemoryStore()

    /** Seconds in which the phone slept, and nothing in the app ran. */
    private var slept = 0L

    private val inFront = MutableStateFlow(false)

    private fun TestScope.link(): RustLink {
        val link = RustLink(
            mac, store, network, wakes, Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false), backgroundScope, now = { NOW + slept + currentTime / 1000 },
            inFront = inFront, clock = { currentTime },
        )
        backgroundScope.launch { link.problems.collect { problems += it } }
        runCurrent()
        return link
    }

    private fun TestScope.pass(ms: Long) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private fun paired(vararg addrs: String = arrayOf(NAME)) {
        mac.devices += "device 1"
        store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", addrs.toList()))
    }

    private fun TestScope.connected(): RustLink = link().also {
        pass(50)
        assertEquals(LinkState.Connected("Studio"), it.state.value)
    }

    @Test
    fun `an address and a code pair with the Mac`() = runTest {
        val link = link()
        assertEquals(LinkState.Unpaired, link.state.value)
        link.pairAt("studio.tail1234.ts.net", "K7MPQ2")
        runCurrent()
        assertEquals(LinkState.Searching("studio.tail1234.ts.net"), link.state.value)
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals("Studio", store.mac())
        link.acknowledgePaired()
        runCurrent()
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertNotNull(link.workspace.value)
        assertEquals("studio.tail1234.ts.net", link.lastAddress)
        val info = checkNotNull(link.mac.value)
        assertEquals("studio.tail1234.ts.net", info.host)
        assertEquals(MacInfo.Route.Tailscale, info.route)
        assertEquals(NOW, info.pairedAt)
    }

    @Test
    fun `each way to fail has its screen`() = runTest {
        val link = link()
        fun fails(reason: Reason, code: String = "K7MPQ2") {
            link.pairAt("studio.tail1234.ts.net", code)
            pass(500)
            assertEquals(LinkState.Unreachable(reason), link.state.value)
        }
        fails(Reason.WrongCode, code = "WRONG2")
        mac.otherVersion = true
        fails(Reason.OtherVersion)
        mac.otherVersion = false
        mac.code = null
        fails(Reason.CodeExpired)
        mac.blocked = true
        fails(Reason.TooManyTries)
        mac.blocked = false
        mac.addrs = emptySet()
        fails(Reason.NotAnswering)
        network.tailscale = false
        fails(Reason.TailscaleOff)
        network.online = false
        fails(Reason.NoNetwork)
        assertTrue(problems.isEmpty())
    }

    @Test
    fun `trying again uses the same address and code`() = runTest {
        mac.addrs = emptySet()
        val link = link()
        link.pairAt("studio.tail1234.ts.net", "K7MPQ2")
        pass(500)
        mac.addrs = setOf(NAME)
        link.retry()
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
    }

    @Test
    fun `a link is only read until the user says so, and then followed inside the tailnet alone`() = runTest {
        mac.addrs = setOf(TAILSCALE)
        val link = link()
        assertEquals(LinkReading.Offer("Studio", "studio.tail1234.ts.net"), link.readLink(LINK))
        pass(500)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertTrue(mac.devices.isEmpty())
        link.pairScanned(LINK)
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals(listOf(TAILSCALE, NAME), store.lastAddresses())
    }

    @Test
    fun `a link that leads nowhere is told`() = runTest {
        val link = link()
        assertEquals(LinkReading.NoLink, link.readLink("https://example.com"))
        assertEquals(LinkReading.NotTailscale, link.readLink(LAN_LINK))
        link.pairScanned("https://example.com")
        link.pairScanned(LAN_LINK)
        pass(100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertEquals(listOf("That isn’t a pairing link from NyX.", "NyX connects through Tailscale. Use your Mac’s Tailscale name."), problems)
    }

    @Test
    fun `an address outside of the tailnet is refused with a reason`() = runTest {
        val link = link()
        assertFalse(link.pairAt("192.168.1.20", "K7MPQ2"))
        assertFalse(link.pairAt("my mac", "K7MPQ2"))
        pass(100)
        assertEquals(LinkState.Unpaired, link.state.value)
        assertEquals(listOf("NyX connects through Tailscale. Use your Mac’s Tailscale name.", "“my mac” isn’t a name or an IP address."), problems)
    }

    @Test
    fun `a Mac that pairs the phone after that was cancelled is told to forget it`() = runTest {
        mac.pairMs = 5_000
        val link = link()
        link.pairAt("studio.tail1234.ts.net", "K7MPQ2")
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
    fun `a Mac that says it does not know the phone does not end the pairing`() = runTest {
        paired()
        val link = connected()
        mac.devices.clear()
        mac.send(Event.Closed)
        pass(1_100)
        assertEquals(LinkState.NotKnown("Studio"), link.state.value)
        assertEquals("Studio", store.mac())
        assertNotNull(store.load())
        // It was not the Mac that said so, or it knows better now.
        mac.devices += "device 1"
        pass(10_100)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `a pairing that the Mac dropped is not tried forever, but looked at when somebody asks`() = runTest {
        paired()
        val link = connected()
        mac.devices.clear()
        mac.send(Event.Closed)
        pass(600_000)
        val tries = mac.connects.size
        assertTrue("$tries", tries <= 6)
        pass(3_600_000)
        assertEquals(tries, mac.connects.size)
        assertEquals(LinkState.NotKnown("Studio"), link.state.value)
        wakes.emit(Unit)
        pass(100)
        assertEquals(tries + 1, mac.connects.size)
        mac.devices += "device 1"
        link.retry()
        pass(100)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `the phone connects as soon as it is paired, also while the page still says so`() = runTest {
        val link = link()
        link.pairAt("studio.tail1234.ts.net", "K7MPQ2")
        pass(200)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals(1, mac.open.size)
    }

    @Test
    fun `a Mac that does not answer is told while somebody looks, and nothing is given up`() = runTest {
        paired()
        val link = connected()
        mac.dead = true
        pass(60_000)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        inFront.value = true
        pass(16_100)
        assertEquals(LinkState.Connected("Studio", answering = false), link.state.value)
        assertEquals(1, mac.open.size)
        // Whatever comes is a sign of life.
        mac.send(Event.Changed(Workspace(emptyList())))
        runCurrent()
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        pass(25_000)
        assertEquals(LinkState.Connected("Studio", answering = false), link.state.value)
        mac.dead = false
        pass(25_000)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals(1, mac.connects.size)
        val asked = mac.requests.size
        inFront.value = false
        pass(60_000)
        assertEquals(asked, mac.requests.size)
    }

    @Test
    fun `a Mac that is far away is not a silent one`() = runTest {
        paired()
        mac.requestMs = 4_500
        inFront.value = true
        val link = connected()
        val said = mutableListOf<LinkState>()
        backgroundScope.launch { link.state.collect { said += it } }
        pass(120_000)
        wakes.emit(Unit)
        pass(20_000)
        assertEquals(listOf<LinkState>(LinkState.Connected("Studio")), said)
        assertEquals("nor is it left for that", 1, mac.connects.size)
        mac.dead = true
        pass(30_000)
        assertEquals(LinkState.Connected("Studio", answering = false), link.state.value)
    }

    @Test
    fun `a Mac that is far away is given the time to open a session`() = runTest {
        paired()
        // Four round trips of 4.6 seconds.
        mac.connectMs = 18_400
        val link = link()
        pass(5_000 + 1_000 + 18_500)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals("the first try is a short one", 2, mac.connects.size)
        mac.send(Event.Closed)
        pass(1_000 + 18_500)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals("what it took is known by now", 3, mac.connects.size)
    }

    @Test
    fun `a long try is not waited for when the network is another one by now`() = runTest {
        paired(NAME, TAILSCALE)
        network.tailscale = false
        // Where there is no Tailscale everything is swallowed.
        mac.connectMs = 60_000
        val link = link()
        pass(2 * 5_000 + 1_000 + 6_000)
        assertEquals("the long try goes on", 3, mac.connects.size)
        assertEquals(true, (link.state.value as LinkState.Reconnecting).tailscaleOff)
        network.tailscale = true
        mac.connectMs = 100
        wakes.emit(Unit)
        pass(200)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        pass(60_000)
        assertEquals("what the long one opens after all is closed", 1, mac.open.size)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `a long try that has just begun gets as long as a short one`() = runTest {
        paired()
        mac.connectMs = 9_000
        val link = link()
        pass(5_000 + 1_000 + 1_000)
        assertEquals(2, mac.connects.size)
        repeat(3) { wakes.emit(Unit) }
        pass(3_900)
        assertEquals("it is not left at once", 2, mac.connects.size)
        pass(200)
        assertEquals("one more, however often it was asked for", 3, mac.connects.size)
        pass(5_000 + 2_000 + 9_100)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals(1, mac.open.size)
    }

    @Test
    fun `pairing again replaces the pairing only once it worked`() = runTest {
        paired()
        val link = connected()
        mac.devices.clear()
        mac.send(Event.Closed)
        pass(1_100)
        link.pairAgain()
        runCurrent()
        assertEquals(LinkState.PairAgain("Studio"), link.state.value)
        link.pairAt("studio.tail1234.ts.net", "WRONG2")
        pass(500)
        link.cancel()
        runCurrent()
        assertEquals(LinkState.PairAgain("Studio"), link.state.value)
        assertEquals("device 1", store.load()?.credentials?.deviceId)
        link.cancel()
        pass(100)
        assertEquals(LinkState.NotKnown("Studio"), link.state.value)
        link.pairAgain()
        link.pairAt("studio.tail1234.ts.net", "K7MPQ2")
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals("new device 1", store.load()?.credentials?.deviceId)
        assertTrue(problems.isEmpty())
    }

    @Test
    fun `a new pairing over a good one has the Mac forget the old device`() = runTest {
        paired()
        val link = connected()
        link.pairScanned(LINK)
        pass(500)
        assertEquals(LinkState.JustPaired("Studio"), link.state.value)
        assertEquals(setOf("new device 1"), mac.devices)
        assertEquals("only the new session is open", 1, mac.open.size)
    }

    @Test
    fun `another version on the Mac is told and looked at again`() = runTest {
        paired()
        mac.otherVersion = true
        val link = link()
        pass(50)
        assertEquals(LinkState.VersionMismatch("Studio"), link.state.value)
        mac.otherVersion = false
        link.retry()
        pass(50)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `without Tailscale on the phone the lost link says so`() = runTest {
        paired()
        val link = connected()
        network.tailscale = false
        mac.vanish()
        pass(50)
        assertEquals(LinkState.Reconnecting("Studio", lastSeen = NOW, tailscaleOff = true), link.state.value)
    }

    @Test
    fun `addresses from outside of the tailnet are never dialled, stored or not`() = runTest {
        paired("192.168.1.20:47600", NAME)
        connected()
        assertEquals(listOf(NAME), mac.connects)
    }

    @Test
    fun `a pairing that cannot be read stays stored`() = runTest {
        val unreadable = object : PairingStore by MemoryStore() {
            var forgotten = false
            override fun mac() = "Studio"
            override fun load(): Pairing? = null
            override fun forget() {
                forgotten = true
            }
        }
        val link = RustLink(mac, unreadable, network, wakes, Phone("Pixel", "0.1.0"), phoneWords(), DialRules(false), backgroundScope)
        runCurrent()
        assertEquals(LinkState.Unpaired, link.state.value)
        assertTrue(!unreadable.forgotten)
    }

    @Test
    fun `a new window is not something this Mac can open`() = runTest {
        paired()
        val link = connected()
        link.newTab(NyxLink.NEW_WINDOW)
        runCurrent()
        assertEquals(listOf<Request>(Request.Watch), mac.requests)
        assertEquals(1, problems.size)
    }

    @Test
    fun `the app starts where it was`() = runTest {
        paired()
        val link = link()
        assertEquals(LinkState.Reconnecting("Studio", tried = false), link.state.value)
        pass(50)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
    }

    @Test
    fun `a lost Mac is looked for with growing pauses`() = runTest {
        paired()
        val link = connected()
        mac.vanish()
        mac.connects.clear()
        runCurrent()
        assertEquals(LinkState.Reconnecting("Studio", lastSeen = NOW), link.state.value)
        assertNotNull(link.workspace.value)
        pass(900)
        assertEquals(0, mac.connects.size)
        for (pause in listOf(200L, 2_050L, 5_050L, 10_050L, 10_050L)) {
            mac.connects.clear()
            pass(pause)
            assertEquals("after $pause", 1, mac.connects.size)
        }
        mac.addrs = setOf(NAME)
        link.retry()
        pass(50)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals("only one session is open", 1, mac.open.size)
    }

    @Test
    fun `every known address is tried, and the good one comes first`() = runTest {
        paired(NAME, TAILSCALE)
        mac.addrs = setOf(TAILSCALE)
        connected()
        assertEquals(listOf(NAME, TAILSCALE), mac.connects)
        assertEquals(listOf(TAILSCALE, NAME), store.lastAddresses())
    }

    @Test
    fun `an agent that waits without an ask has a dialog open, unless the Mac says only words`() = runTest {
        paired()
        mac.workspace = SampleWorkspace.waiting(NOW).changePane(11) { it.copy(question = "dialog open") }
        assertTrue(checkNotNull(connected().workspace.value.pane(11)).hasDialog)
        mac.features -= "agent"
        assertFalse(checkNotNull(connected().workspace.value.pane(11)).hasDialog)
    }

    private fun workspace(vararg since: Long?) = Workspace(
        listOf(Window(1, 1, listOf(Tab(1, "api", null, null, Layout.Leaf(1), since.mapIndexed { at, it ->
            Pane(at + 1L, "claude", Pane.Kind.Agent, Pane.State.Finished, since = it)
        })))),
    )

    @Test
    fun `it knows whether NyX was started again while it was away`() = runTest {
        paired()
        mac.workspace = workspace(100, 200, null)
        val link = connected()
        val first = link.run.value
        assertTrue(first.sure)
        fun back(now: Workspace) {
            mac.vanish()
            runCurrent()
            assertEquals(first.copy(link.run.value.number, sure = false), link.run.value)
            mac.workspace = now
            mac.addrs = setOf(NAME)
            pass(15_000)
        }
        // One of them did something meanwhile.
        back(workspace(100, 250, null))
        assertEquals(first, link.run.value)
        // The same panes to look at, but nothing is as old as it was.
        back(workspace(900, 901, null))
        assertEquals(Run(first.number + 1), link.run.value)
        mac.send(Event.Changed(workspace(950, 951)))
        pass(50)
        assertEquals("while it is there it is one run", Run(first.number + 1), link.run.value)
    }

    @Test
    fun `the Mac says itself which run it is`() = runTest {
        paired()
        mac.workspace = workspace(100)
        mac.run = "5f0c"
        val link = connected()
        val first = link.run.value
        assertEquals("5f0c" to true, first.word to first.sure)
        fun back(word: String?, now: Workspace) {
            mac.vanish()
            runCurrent()
            assertFalse(link.run.value.sure)
            mac.run = word
            mac.workspace = now
            mac.addrs = setOf(NAME)
            pass(15_000)
        }
        back("5f0c", workspace(900))
        assertEquals("nothing is as it was, and it is the same run", first, link.run.value)
        back("77aa", workspace(900))
        assertEquals("all is as it was, and it is another", Run(first.number + 1, word = "77aa"), link.run.value)
    }

    private fun RustLink.lastSeen() = (state.value as LinkState.Reconnecting).lastSeen!! - NOW

    @Test
    fun `a Mac that had nothing to say for an hour was there all the time`() = runTest {
        paired()
        val link = connected()
        pass(3_600_000)
        mac.vanish()
        runCurrent()
        assertTrue("${link.lastSeen()}", link.lastSeen() in 3_600 - 80L..3_600)
    }

    @Test
    fun `what the Mac did while the phone slept is not known`() = runTest {
        paired()
        val link = connected()
        pass(10_000)
        slept = 7_200
        pass(25_000)
        mac.vanish()
        runCurrent()
        assertTrue("${link.lastSeen()}", link.lastSeen() < 60)
    }

    @Test
    fun `a new network finds a dead connection out`() = runTest {
        paired()
        val link = connected()
        mac.dead = true
        wakes.emit(Unit)
        pass(4_100)
        assertEquals(LinkState.Reconnecting("Studio", lastSeen = NOW), link.state.value)
        mac.dead = false
        wakes.emit(Unit)
        pass(100)
        assertEquals(LinkState.Connected("Studio"), link.state.value)
        assertEquals(1, mac.open.size)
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
        runCurrent()
        link.newTab(1)
        runCurrent()
        assertTrue(link.answer(7, "yes").isSuccess)
        runCurrent()
        assertEquals(listOf(Request.Watch, Request.NewTab(1), Request.Answer(7, "yes")), mac.requests)
        mac.refusal = CoreError(CoreError.REFUSED, "there is no window 9.")
        link.newTab(9)
        runCurrent()
        assertEquals(listOf("Couldn’t open a tab: there is no window 9."), problems)
        mac.vanish()
        runCurrent()
        assertEquals("Couldn’t send the answer: the connection was lost.", link.answer(7, "yes").exceptionOrNull()?.message)
    }

    private companion object {
        const val NOW = 1_700_000_000L
    }
}
