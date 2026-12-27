package dev.nyx.android.link.real

import dev.nyx.android.link.Layout
import kotlinx.serialization.json.JsonNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The texts are as `android/core` and `docs/remote.md` have them. */
class CoreJsonTest {
    @Test
    fun `requests are written as the protocol has them`() {
        assertEquals("""{"t":"watch"}""", CoreJson.write(Request.Watch))
        assertEquals("""{"t":"ping"}""", CoreJson.write(Request.Ping))
        assertEquals("""{"t":"forget"}""", CoreJson.write(Request.Forget))
        assertEquals("""{"t":"new_tab","window":1}""", CoreJson.write(Request.NewTab(1)))
        assertEquals("""{"t":"answer","pane":7,"text":"yes"}""", CoreJson.write(Request.Answer(7, "yes")))
        assertEquals("""{"device_id":"ab","key":"cd"}""", CoreJson.write(Credentials("ab", "cd")))
    }

    @Test
    fun `an answer is what was asked for, or an error`() {
        assertEquals(
            Answer.Ok(Paired("ab", "cd", "Studio", "studio:47600")),
            CoreJson.answer<Paired>("""{"addr":"studio:47600","device_id":"ab","key":"cd","mac_name":"Studio","ok":true}"""),
        )
        assertEquals(
            Answer.Ok(Session(3, "Studio")),
            CoreJson.answer<Session>("""{"handle":3,"mac":"Studio","nyx":"0.1.0","proto":1,"ok":true}"""),
        )
        assertEquals(Answer.Ok(JsonNull), CoreJson.reply("""{"ok":true,"result":null}"""))
        assertEquals(
            Answer.Failed(CoreError("refused", "there is no pane 9")),
            CoreJson.reply("""{"ok":false,"error":{"kind":"refused","text":"there is no pane 9"}}"""),
        )
        assertEquals(Answer.Failed(CoreError("busy")), CoreJson.answer<Session>("""{"ok":false,"error":{"kind":"busy"}}"""))
    }

    @Test
    fun `what cannot be read is an error, not a crash`() {
        for (text in listOf(null, "", "[]", "{}", """{"ok":true}""", """{"ok":false}""", """{"ok":{}}""")) {
            val answer = CoreJson.answer<Session>(text)
            assertEquals(text, CoreError.OTHER, (answer as Answer.Failed).error.kind)
        }
        assertTrue(CoreJson.event("no JSON") is Event.Closed)
    }

    @Test
    fun `an event that a newer Mac sends is passed over`() {
        assertEquals(Event.Unknown, CoreJson.event("""{"t":"dance"}"""))
        assertEquals(Event.Unknown, CoreJson.event("""{"t":"term","pane":7,"screen":"another shape"}"""))
    }

    @Test
    fun `events carry the workspace`() {
        val event = CoreJson.event(
            """{"t":"workspace","workspace":{"windows":[{"id":1,"number":1,"tabs":[{"id":3,"title":"🎉","folder":null,
            "branch":null,"layout":{"type":"split","vertical":true,"ratio":0.5,"first":{"type":"pane","pane":7},
            "second":{"type":"pane","pane":8}},"panes":[]}]}]}}""",
        ) as Event.Changed
        val tab = event.workspace.windows.single().tabs.single()
        assertEquals("🎉", tab.title)
        assertEquals(Layout.Split(true, 0.5f, Layout.Leaf(7), Layout.Leaf(8)), tab.layout)
        assertEquals(Event.Closed("gone"), CoreJson.event("""{"t":"closed","reason":"gone"}"""))
    }

    @Test
    fun `the key is not printed`() {
        val paired = Paired("ab", "secret", "Studio", "studio:47600")
        assertFalse(listOf(paired, paired.credentials, Pairing.of(paired, emptyList(), now = 5)).toString().contains("secret"))
    }
}
