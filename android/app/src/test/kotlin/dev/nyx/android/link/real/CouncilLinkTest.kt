package dev.nyx.android.link.real

import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilOutcome
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NeedKind
import dev.nyx.android.link.WorkspaceJson
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val ID = "cn_7k"
private const val NOW = 1_800_000_000L

/** The Councils of a real Mac, and above all that nothing is done twice or forgotten without a word. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class CouncilLinkTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }

    private class Kept(var taps: String = "") : TapStore {
        override fun read() = taps
        override fun write(taps: String) {
            this.taps = taps
        }
    }

    private val store = Kept()

    private fun with(test: suspend TestScope.(CouncilLink) -> Unit) = runTest {
        val pairing = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, pairing, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false),
            backgroundScope, now = { NOW },
        )
        runCurrent()
        advanceTimeBy(100)
        test(RustCouncilLink(link.wire, mac, store).also { runCurrent() })
    }

    private fun acts() = mac.requests.filterIsInstance<Request.CouncilAct>()

    private fun says(json: String) = CoreJson.reply("""{"ok":true,"result":$json}""")

    private fun send(event: String) = mac.send(CoreJson.event(event))

    private suspend fun TestScope.act(link: CouncilLink, what: JsonElement = CouncilDo.pause, wait: Long = 100): CouncilOutcome =
        async { link.act(ID, null, what) }.also {
            advanceTimeBy(wait)
            runCurrent()
        }.await()

    @Test
    fun `the list and one Council are watched while they are looked at`() = with { link ->
        assertFalse(mac.requests.any { it is Request.CouncilWatch })
        backgroundScope.launch { link.councils.collect {} }
        val looking = backgroundScope.launch { link.council(ID, null).collect {} }
        runCurrent()
        assertEquals(setOf(Request.CouncilWatch(), Request.CouncilWatch(ID)), mac.requests.filterIsInstance<Request.CouncilWatch>().toSet())
        send("""{"t":"councils","councils":{"type":"ready","value":[{"id":"$ID","seq":3,"title":"Edit reviews","phase":"talking","need":{"is":"decide","on":"d3","waits":6,"of":1}}],"readAt":$NOW}}""")
        send(
            """{"t":"council","council":"$ID","view":{"type":"ready","readAt":$NOW,"value":{"id":"$ID","seq":3,"branch":"main","title":"Edit reviews","mode":"blind","phase":"talking",
            "seats":[{"id":"a","name":"Claude Code","state":"present","known":{"by":"word"}}],
            "rows":[{"id":"d3","revision":"d3@2#9f2c41","hash":"9f2c41aa","title":"What is sent?","sign":"<>","word":"disputed","turns":4}],"of":1,
            "needs":[{"is":{"decide":"d3"},"urgent":true,"question":"What is sent?","ways":[{"take_this":"a"},"later"],"waits":{"agents":2,"tasks":0,"experiments":0,"points":0}},
                     {"is":{"approve":{"plan":"7be2","changed":["d3"]}}},{"is":"talk_rests"},{"is":{"something_new":{"x":1}}}],
            "branches":[{"id":"b1","name":"Less work","from":"main","state":{"archived":"why"}}],"plan":{"name":"plan 1 · 7be2","n":1,"hash":"7be2","holds":false,"held":[]},
            "wakes":{"allowed":true,"left":3,"limit":20},"from_a_newer_mac":[1]}}}""",
        )
        runCurrent()
        assertEquals("decide" to "d3", link.councils.value.valueOrNull()?.single()?.need?.run { kind to on })
        val view = link.council(ID, null).value.valueOrNull()!!
        assertEquals(2, view.row("d3")?.n)
        assertEquals(listOf(NeedKind.DECIDE, NeedKind.APPROVE, NeedKind.TALK_RESTS, "something_new"), view.needs.map { it.kind })
        assertEquals(listOf("d3", null, null, null), view.needs.map { it.on })
        assertEquals("7be2", view.needs[1].has("plan"))
        assertTrue(view.needs[0].offers("later"))
        assertNull(view.inBranch)
        looking.cancel()
        advanceTimeBy(20_000)
        runCurrent()
        assertTrue(Request.CouncilUnwatch(ID) in mac.requests)
    }

    @Test
    fun `an act is kept before it is sent, and forgotten with the answer`() = with { link ->
        mac.replies = {
            if (it is Request.CouncilAct) assertTrue("it is kept first", it.op in store.taps)
            says("""{"ok":true,"seq":4,"revision":"d3@3#aa"}""")
        }
        assertEquals(CouncilOutcome.Done("d3@3#aa"), act(link))
        assertEquals("", store.taps)
        assertEquals(emptyList<CouncilTap>(), link.taps.value)
    }

    @Test
    fun `a refusal is told in the words of the Mac`() = with { link ->
        mac.replies = { says("""{"ok":false,"error":"stale_revision","say":"It has another wording now, so nothing was decided.","now":{"revision":"d3@4#b"}}""") }
        assertEquals(CouncilOutcome.Refused("It has another wording now, so nothing was decided.", isStale = true), act(link))
        assertEquals(emptyList<CouncilTap>(), link.taps.value)
        mac.replies = { Answer.Failed(CoreError(CoreError.REFUSED, "there is no such Council")) }
        assertTrue(act(link) is CouncilOutcome.NotSent)
        assertEquals(emptyList<CouncilTap>(), link.taps.value)
    }

    @Test
    fun `without an answer nothing is sent again before the person wants it`() = with { link ->
        backgroundScope.launch { link.council(ID, null).collect {} }
        runCurrent()
        mac.replies = { if (it is Request.CouncilAct) Answer.Failed(CoreError(CoreError.TIMED_OUT)) else says("null") }
        assertTrue(act(link) is CouncilOutcome.Unheard)
        assertEquals(CouncilTap.State.Lost, link.taps.value.single().state)
        // The link is there still: the Council is asked for anew, as it may be the same and then nothing would come.
        assertEquals(2, mac.requests.count { it == Request.CouncilWatch(ID) })
        assertEquals(1, mac.requests.count { it == Request.CouncilUnwatch(ID) })
        send("""{"t":"council","council":"$ID","view":{"type":"ready","value":{"id":"$ID","seq":4}}}""")
        advanceTimeBy(60_000)
        runCurrent()
        assertEquals(CouncilTap.State.Asks, link.taps.value.single().state)
        assertEquals(1, acts().size)
        mac.replies = { says("""{"ok":true,"again":true}""") }
        val again = async { link.again(link.taps.value.single().op) }
        runCurrent()
        assertEquals(CouncilOutcome.Done(), again.await())
        assertEquals("the same name, so that it is done once", 1, acts().map { it.op }.toSet().size)
        assertEquals(2, acts().size)
        assertEquals("", store.taps)
    }

    @Test
    fun `what waited when the app was ended is there when it is started`() {
        val tap = CouncilTap("op_1", ID, null, CouncilDo.approve("7be2"), NOW * 1000, CouncilTap.State.Sent)
        store.taps = WorkspaceJson.encodeToString(KeptTaps(listOf(tap)))
        with { link ->
            assertEquals(listOf(tap.copy(state = CouncilTap.State.Lost)), link.taps.value)
            assertEquals(emptyList<Request>(), acts())
            link.letGo("op_1")
            runCurrent()
            assertEquals("", store.taps)
        }
    }

    @Test
    fun `without a link nothing is kept for later`() = with { link ->
        mac.vanish()
        advanceTimeBy(1_000)
        runCurrent()
        assertTrue(act(link) is CouncilOutcome.NotSent)
        assertEquals("", store.taps)
        assertEquals(emptyList<Request>(), acts())
    }

    @Test
    fun `a long text is put together from its pieces, whatever the letters`() = with { link ->
        val text = """{"id":"d3","revision":"d3@2#9f2c41","title":"Gửi gì?","text":"${"ố".repeat(70_000)}","misses":[1]}"""
        val bytes = text.encodeToByteArray()
        mac.replies = { request ->
            request as Request.CouncilThing
            var end = minOf(request.from.toInt() + request.max, bytes.size)
            while (end < bytes.size && bytes[end].toInt() and 0xC0 == 0x80) end--
            val part = bytes.copyOfRange(request.from.toInt(), end).decodeToString()
            says("""{"id":"d3","from":${request.from},"bytes":${bytes.size},"part":${JsonPrimitive(part)}}""")
        }
        val point = async { link.point(ID, null, "d3") }
        runCurrent()
        assertEquals("ố".repeat(70_000), point.await().getOrThrow().text)
        assertTrue(mac.requests.filterIsInstance<Request.CouncilThing>().size > 3)
    }

    @Test
    fun `one that changes while it is read is not put together from both`() = with { link ->
        mac.replies = { request ->
            request as Request.CouncilThing
            says("""{"id":"d3","from":${request.from},"bytes":${if (request.from == 0L) 40 else 50},"part":"{\"id\""}""")
        }
        val point = async { link.point(ID, null, "d3") }
        runCurrent()
        assertTrue(point.await().isFailure)
    }

    @Test
    fun `a Council that is gone says so`() = with { link ->
        backgroundScope.launch { link.council(ID, "b1").collect {} }
        runCurrent()
        send("""{"t":"council","council":"$ID","branch":"b1","view":{"type":"failed","message":"there is no such Council"}}""")
        runCurrent()
        assertTrue(link.council(ID, "b1").value is Loaded.Failed)
        assertTrue(Request.CouncilWatch(ID, "b1") in mac.requests)
    }
}
