package dev.nyx.android.link.real

import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookKey
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.LookTarget.Kind
import dev.nyx.android.link.LookWay
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.Untyped
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Pictures and notes of a real Mac, on one session after the other. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LookLinkTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }
    private val page = LookTarget(Kind.Pane, 7)
    private val screen = LookTarget(Kind.Screen, 1)
    private val problems = mutableListOf<String>()

    private fun with(test: suspend TestScope.(LookLink) -> Unit) = runTest {
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, store, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false),
            backgroundScope, now = { 1_800_000_000L },
        )
        backgroundScope.launch { link.problems.collect { problems += it } }
        test(RustLookLink(link.wire))
    }

    private fun TestScope.pass(ms: Long = 100) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private fun ok(json: String): Answer<JsonElement> = CoreJson.reply("""{"ok":true,"result":$json}""")
    private fun no(why: String) = Answer.Failed(CoreError(CoreError.REFUSED, why))
    private fun wire(width: Int) = WireShot("image/png", "AQID", width, 10)
    private fun shots() = mac.requests.filter { it is Request.LookWatch || it is Request.LookUnwatch }

    private fun CoroutineScope.follow(look: LookLink, target: LookTarget, into: MutableList<LookNews>): Job =
        launch { look.watch(target, 1200, 2_000).collect { into += it } }

    @Test
    fun `a target is watched while somebody looks`() = with { look ->
        val seen = mutableListOf<LookNews>()
        val job = follow(look, page, seen)
        pass()
        assertEquals(listOf(Request.LookWatch(page, 1200, 2_000)), shots())
        mac.send(Event.Look(page, wire(20)))
        mac.send(Event.Look(screen, wire(30)))
        pass()
        val shot = (seen.last() as LookNews.Shot).shot
        assertEquals(20, shot.width)
        assertArrayEquals(byteArrayOf(1, 2, 3), shot.picture.bytes)

        mac.send(Event.LookFailed(page, "NyX needs Screen Recording permission on this Mac"))
        pass()
        assertEquals(LookNews.Refused("NyX needs Screen Recording permission on this Mac."), seen.last())
        mac.send(Event.Look(page, wire(21)))
        pass()
        assertEquals(21, (seen.last() as LookNews.Shot).shot.width)

        job.cancel()
        pass()
        assertEquals(Request.LookUnwatch(page), shots().last())
        val count = seen.size
        mac.send(Event.Look(page, wire(22)))
        pass()
        assertEquals(count, seen.size)
    }

    @Test
    fun `a slow reader gets the newest picture`() = with { look ->
        val seen = mutableListOf<Int>()
        val job = launch {
            look.watch(page, 1200, 2_000).collect {
                if (it is LookNews.Shot) seen += it.shot.width
                kotlinx.coroutines.delay(1_000)
            }
        }
        pass()
        (1..5).forEach { mac.send(Event.Look(page, wire(it))) }
        pass(3_000)
        assertEquals(listOf(5), seen)
        job.cancel()
    }

    @Test
    fun `it is watched again after a lost connection`() = with { look ->
        val seen = mutableListOf<LookNews>()
        val job = follow(look, page, seen)
        pass()
        mac.vanish()
        pass()
        assertEquals(LookNews.Lost, seen.last())
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals(2, shots().filterIsInstance<Request.LookWatch>().size)
        mac.send(Event.Look(page, wire(20)))
        pass()
        assertTrue(seen.last() is LookNews.Shot)
        job.cancel()
    }

    @Test
    fun `two are watched at most, and a third waits for its turn`() = with { look ->
        val jobs = listOf(page, screen, LookTarget(Kind.Window, 1)).map { follow(look, it, mutableListOf()) }
        pass()
        assertEquals(2, shots().size)
        jobs[0].cancel()
        pass()
        assertTrue(Request.LookUnwatch(page) in shots())
        assertEquals(LookTarget(Kind.Window, 1), shots().filterIsInstance<Request.LookWatch>().last().target)
        jobs.forEach { it.cancel() }
    }

    @Test
    fun `one that leaves does not end it for the other`() = with { look ->
        val first = follow(look, page, mutableListOf())
        pass()
        val second = follow(look, page, mutableListOf())
        first.cancel()
        pass()
        assertEquals(1, shots().size)
        second.cancel()
        pass()
        assertEquals(Request.LookUnwatch(page), shots().last())
    }

    @Test
    fun `a watch the Mac refuses is asked for again only when the person wants it`() = with { look ->
        mac.replies = { if (it is Request.LookWatch) no("this page is private") else ok("null") }
        val seen = mutableListOf<LookNews>()
        val job = follow(look, page, seen)
        pass(10_000)
        assertEquals(LookNews.Refused("This page is private."), seen.last())
        assertEquals(1, shots().size)
        mac.replies = { ok("null") }
        look.again(page)
        pass()
        assertEquals(2, shots().size)
        job.cancel()
    }

    @Test
    fun `targets are told apart, and an unknown one is left out`() = with { look ->
        pass()
        mac.replies = {
            ok("""[{"type":"pane","id":7,"title":"Shop","kind":"web"},{"type":"pane","id":8,"title":"sh","kind":"terminal"},
                {"type":"window","id":1,"title":"✳ shop"},{"type":"hologram","id":3},
                {"type":"screen","id":2,"name":"Built-in","width":3024,"height":1964}]""")
        }
        val offers = look.targets().getOrThrow()
        assertEquals(listOf("Shop", "sh", "shop", "Built-in"), offers.map { it.name })
        assertEquals(listOf(true, false, false, false), offers.map { it.isWeb })
        assertEquals(LookTarget(Kind.Screen, 2), offers.last().target)
        assertEquals(3024, offers.last().width)
    }

    @Test
    fun `what is done to a page is asked for in the words of the protocol`() = with { look ->
        pass()
        mac.requests.clear()
        val acts = listOf(
            LookAct.Tap(0.5f, 1.2f), LookAct.Scroll(0f, -0.5f), LookAct.Text("sam"), LookAct.Press(LookKey.Enter), LookAct.Go(LookWay.Back),
        )
        acts.forEach { assertTrue(look.act(page, it).isSuccess) }
        assertEquals(
            listOf(
                """{"t":"look_tap","target":{"type":"pane","id":7},"x":0.5,"y":1.0}""",
                """{"t":"look_scroll","target":{"type":"pane","id":7},"dx":0.0,"dy":-0.5}""",
                """{"t":"look_text","target":{"type":"pane","id":7},"text":"sam"}""",
                """{"t":"look_key","target":{"type":"pane","id":7},"key":"Enter"}""",
                """{"t":"look_nav","target":{"type":"pane","id":7},"do":"back"}""",
            ),
            mac.requests.map { CoreJson.write(it) },
        )
        mac.replies = { no("a window can only be looked at") }
        assertEquals("A window can only be looked at.", look.act(page, LookAct.Tap(0f, 0f)).exceptionOrNull()?.message)
    }

    @Test
    fun `of a long text only what did not get into the page comes back`() = with { look ->
        pass()
        val text = "a".repeat(1_000) + "b".repeat(1_000) + "c"
        mac.replies = { if (it is Request.LookText && it.text.startsWith("b")) no("the page is gone") else ok("null") }
        val refused = look.act(page, LookAct.Text(text)).exceptionOrNull() as Untyped
        assertEquals("b".repeat(1_000) + "c", refused.rest)
        assertEquals("The page is gone.", refused.message)
        mac.replies = { Answer.Failed(CoreError(CoreError.TIMED_OUT)) }
        assertEquals(
            "Couldn’t do that: the Mac didn’t reply in time. It may have been done all the same. Look before you try again.",
            look.act(page, LookAct.Tap(0f, 0f)).exceptionOrNull()?.message,
        )
        val unsure = look.act(page, LookAct.Text("sam")).exceptionOrNull() as Untyped
        assertEquals("sam", unsure.rest)
        assertTrue(unsure.message, "may have it already" in unsure.message.orEmpty())
        mac.vanish()
        pass()
        val away = look.act(page, LookAct.Text("sam")).exceptionOrNull() as Untyped
        assertFalse("it was never on its way", "may have it already" in away.message.orEmpty())
    }

    @Test
    fun `notes come newest first, and all again on the next session`() = with { look ->
        pass()
        assertTrue(Request.NotesWatch in mac.requests)
        listOf(1L, 3L, 2L, 3L).forEach { mac.send(Event.Note(PhoneNote(it, "note $it"))) }
        pass()
        assertEquals(listOf(3L, 2L, 1L), look.notes.value.map { it.id })
        mac.vanish()
        pass()
        assertEquals("they can still be read", 3, look.notes.value.size)
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        mac.send(Event.Note(PhoneNote(3, "note 3")))
        pass()
        assertEquals(listOf(3L), look.notes.value.map { it.id })

        mac.replies = { ok("""{"mime":"image/gif","data":"AQID","width":3,"height":1}""") }
        assertEquals("image/gif", (look.notePicture(3, 512) as Loaded.Ready).value.mime)
        val there = look.notes.value
        mac.replies = { no("they are kept") }
        look.clearNotes()
        pass()
        assertEquals("they stay, and it is said why", there to listOf("Couldn’t clear them: they are kept."), look.notes.value to problems)
        mac.replies = { ok("null") }
        assertTrue(look.clearNotes().isSuccess)
        assertTrue(look.notes.value.isEmpty())
    }

    @Test
    fun `a Mac that has no notes is not asked for them`() {
        mac.features = listOf("term")
        with { pass(); assertTrue(Request.NotesWatch !in mac.requests) }
    }
}
