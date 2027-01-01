package dev.nyx.android.words

import dev.nyx.android.agent.markdown.Documents
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class PlainSymbolsTest {
    @Test
    fun `the keys of a player become letters every phone has`() {
        assertEquals("● Ran it", plainSymbols("⏺ Ran it"))
        assertEquals("▶\uFE0E ‖ ■ ◀\uFE0E ▲ ▼", plainSymbols("⏵ ⏸ ⏹ ⏴ ⏶ ⏷"))
    }

    @Test
    fun `a symbol that has a letter is asked for as one`() {
        assertEquals("▶\uFE0E ✔\uFE0E ⚠\uFE0E ✳\uFE0E", plainSymbols("▶ ✔ ⚠ ✳"))
        assertEquals("not twice", "✔\uFE0E", plainSymbols("✔\uFE0E"))
    }

    @Test
    fun `emoji stay what they are`() {
        for (text in listOf("😀 ✅ ❌ ⭐", "❤\uFE0F", "⏺\uFE0F", "👩\u200D⚕\uFE0F", "👩\u200D⚕", "✌\uD83C\uDFFD", "🏳\uFE0F\u200D⚧\uFE0F", "1\uFE0F\u20E3")) {
            assertEquals(text, plainSymbols(text))
        }
        val text = "Fix the login"
        assertSame(text, plainSymbols(text))
    }

    @Test
    fun `what the Mac says of a step comes with letters`() {
        val step = AgentJson.decodeFromString<AgentItem>("""{"type":"step","id":"1","kind":"Run","title":"⏺ make","excerpt":"⏹ \u001b[31mfailed"}""")
        assertEquals("● make" to "■ \u001b[31mfailed", (step as AgentItem.Step).title to step.excerpt)
    }

    @Test
    fun `what may be sent or copied stays as it was written`() {
        val option = AgentJson.decodeFromString<AgentAsk.Option>("""{"label":"⏺ Run it ✔"}""")
        assertEquals("⏺ Run it ✔", option.label)
        assertEquals("● Run it ✔\uFE0E", option.shown)
        assertEquals("✔ done", Documents.code("✔ done", null, TerminalColors.Light, plain = false).text)
        assertEquals("✔\uFE0E done", Documents.code("✔ done", null, TerminalColors.Light).text)
    }
}
