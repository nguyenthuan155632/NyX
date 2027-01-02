package dev.nyx.android.link.real

import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a real Mac says of the limits of the agents, and what is made of it. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UsageLinkTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }

    private fun with(test: suspend TestScope.(UsageLink) -> Unit) = runTest {
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, store, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false),
            backgroundScope, now = { 1_800_000_000L },
        )
        runCurrent()
        advanceTimeBy(100)
        test(RustUsageLink(link.wire))
    }

    private suspend fun TestScope.ask(link: UsageLink, fresh: Boolean = false): Result<Usage> = async { link.usage(fresh) }.also {
        advanceTimeBy(100)
        runCurrent()
    }.await()

    private fun says(json: String) { mac.replies = { CoreJson.reply("""{"ok":true,"result":$json}""") } }

    @Test
    fun `the limits are read, with all that can be left out`() = with { link ->
        says("""{"programs":[
            {"program":"claude","from":"account","seen_at":1798860000,"plan":"max","windows":[
              {"minutes":300,"used_pct":12},
              {"minutes":10080,"used_pct":41,"resets_at":1799280000},
              {"minutes":10080,"used_pct":66,"resets_at":1799280000,"label":"Opus","seen_at":1798850000}]},
            {"program":"codex","error":"Codex is not signed in on the Mac: run codex login there"}]}""")
        val windows = listOf(
            UsageWindow(300, 12),
            UsageWindow(10_080, 41, 1_799_280_000),
            UsageWindow(10_080, 66, 1_799_280_000, "Opus", 1_798_850_000),
        )
        val (claude, codex) = ask(link).getOrThrow().programs
        assertEquals(ProgramUsage("claude", windows, "account", 1_798_860_000, "max"), claude)
        assertFalse(claude.isFromStatusLine)
        assertEquals(ProgramUsage("codex", error = "Codex is not signed in on the Mac: run codex login there."), codex)
    }

    @Test
    fun `an error can stand beside windows, and what is new is passed over`() = with { link ->
        says("""{"programs":[
            {"program":"claude","from":"status","seen_at":1,"windows":[{"minutes":300,"used_pct":7,"colour":1}],"error":"the Mac could not reach it","team":{}},
            {"program":"another","from":"somebody new","seen_at":2,"windows":[{"minutes":60,"used_pct":100}]}],"more":[]}""")
        val (claude, another) = ask(link).getOrThrow().programs
        assertEquals(listOf(UsageWindow(300, 7)) to "The Mac could not reach it.", claude.windows to claude.error)
        assertTrue(claude.isFromStatusLine)
        assertEquals("another", another.program)
        assertFalse(another.isFromStatusLine)
        says("""{"programs":[]}""")
        assertEquals(Usage(), ask(link).getOrThrow())
    }

    @Test
    fun `the clock of the Mac is read, and what is no time is passed over`() = with { link ->
        suspend fun TestScope.now(json: String): Long? {
            says("""{"programs":[{"program":"claude"}],"now":$json}""")
            return ask(link).getOrThrow().also { assertEquals(1, it.programs.size) }.now
        }
        assertEquals(listOf(1_800_000_007L, 1_800_000_007L), listOf("1800000007", "1800000007.9").map { now(it) })
        assertEquals(List(7) { null }, listOf("null", "\"soon\"", "{}", "[1]", "0", "-5", "1800000007000").map { now(it) })
    }

    @Test
    fun `it is asked anew only when the person wants that`() = with { link ->
        says("""{"programs":[]}""")
        ask(link)
        assertEquals("""{"t":"usage"}""", CoreJson.write(mac.requests.last()))
        ask(link, fresh = true)
        assertEquals("""{"t":"usage","fresh":true}""", CoreJson.write(mac.requests.last()))
    }

    @Test
    fun `a refusal of all of it is told`() = with { link ->
        mac.replies = { Answer.Failed(CoreError(CoreError.REFUSED, "NyX quits")) }
        assertEquals("Couldn’t read the usage: NyX quits.", ask(link).exceptionOrNull()?.message)
    }
}
