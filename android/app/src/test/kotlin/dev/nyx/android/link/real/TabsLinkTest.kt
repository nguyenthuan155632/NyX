package dev.nyx.android.link.real

import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What is asked of a real Mac about its tabs, and what is made of its answers. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TabsLinkTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }

    private fun with(test: suspend TestScope.(TabsLink) -> Unit) = runTest {
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, store, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false),
            backgroundScope, now = { 1_800_000_000L },
        )
        runCurrent()
        advanceTimeBy(100)
        test(RustTabsLink(link.wire))
    }

    private suspend fun <T> TestScope.take(what: suspend () -> T): T = async { what() }.also {
        advanceTimeBy(100)
        runCurrent()
    }.await()

    private fun answer(json: String): Answer<JsonElement> = CoreJson.reply("""{"ok":true,"result":$json}""")
    private fun says(json: String) { mac.replies = { answer(json) } }
    private fun refuses(why: String) { mac.replies = { Answer.Failed(CoreError(CoreError.REFUSED, why)) } }

    @Test
    fun `the options are read, and what is missing is nothing`() = with { tabs ->
        says("""{"folders":[{"id":"ab","label":"~/code/web"}],"programs":[{"program":"shell"},
            {"program":"claude","models":[{"id":"m[1m]","name":"Opus"}],"efforts":["low"],"modes":["plan"],"colour":1}]}""")
        val claude = SessionProgram("claude", listOf(SessionModel("m[1m]", "Opus")), listOf("low"), listOf("plan"))
        val all = SessionOptions(listOf(SessionFolder("ab", "~/code/web")), listOf(SessionProgram("shell"), claude))
        assertEquals(all, take { tabs.options() }.getOrThrow())
    }

    @Test
    fun `a new session is asked for with what was chosen, and its refusal is told`() = with { tabs ->
        says("""{"pane":52}""")
        val order = TabOrder(1, "ab", "claude", effort = "high", prompt = "Fix it")
        assertEquals(52L, take { tabs.start(order) }.getOrThrow())
        assertEquals(Request.NewSession(1, "ab", "claude", effort = "high", prompt = "Fix it"), mac.requests.last())
        refuses("this folder is not open on the Mac any more")
        assertEquals("Couldn’t start a new session: this folder is not open on the Mac any more.", take { tabs.start(order) }.exceptionOrNull()?.message)
    }

    @Test
    fun `a tab is renamed, and is closed unless something runs in it`() = with { tabs ->
        says("null")
        take { tabs.rename(3, "") }.getOrThrow()
        assertEquals(Request.RenameTab(3, ""), mac.requests.last())
        says("""{"type":"running","commands":["pnpm dev"],"others":1}""")
        assertEquals(TabClosing.Running(listOf("pnpm dev"), 1), take { tabs.close(3, false) }.getOrThrow())
        says("""{"type":"closed"}""")
        assertEquals(TabClosing.Closed, take { tabs.close(3, true) }.getOrThrow())
        assertEquals(Request.CloseTab(3, true), mac.requests.last())
        assertEquals("""{"t":"close_tab","tab":3,"force":true}""", CoreJson.write(mac.requests.last()))
        refuses("this is the last tab")
        assertEquals("Couldn’t close the tab: this is the last tab.", take { tabs.close(3, false) }.exceptionOrNull()?.message)
    }

    @Test
    fun `what was listed goes back with the yes, and a new list comes as one`() = with { tabs ->
        says("""{"type":"running","commands":["pnpm dev"],"listed":"5f0c"}""")
        assertEquals(TabClosing.Running(listOf("pnpm dev"), listed = "5f0c"), take { tabs.close(3, false) }.getOrThrow())
        says("""{"type":"running","commands":["vim"],"listed":"77aa"}""")
        assertEquals(TabClosing.Running(listOf("vim"), listed = "77aa"), take { tabs.close(3, true, "5f0c") }.getOrThrow())
        assertEquals("""{"t":"close_tab","tab":3,"force":true,"listed":"5f0c"}""", CoreJson.write(mac.requests.last()))
    }
}
