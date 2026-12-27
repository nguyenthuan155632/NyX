package dev.nyx.android.link.real

import dev.nyx.android.attach.onPhone
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.Upload
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UploadLinkTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }
    private val picture = Upload(onPhone(400), "image/png", "sketch")

    private fun with(test: suspend TestScope.(RustUploadLink) -> Unit) = runTest {
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, store, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false), backgroundScope,
        )
        pass(100)
        test(RustUploadLink(link.wire))
    }

    private fun TestScope.pass(ms: Long) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private fun why(result: Result<*>) = (result.exceptionOrNull() as NotTaken).why

    @Test
    fun `a picture is sent, and its word goes with the text or into the terminal`() = with { link ->
        val sent = mutableListOf<Int>()
        assertEquals("picture 1", link.upload(picture) { sent += it }.getOrThrow())
        assertEquals(listOf(100, 200, 300, 400), sent)
        link.reply(7, "", listOf("picture 1")).getOrThrow()
        link.paste(8, "picture 1").getOrThrow()
        assertEquals(listOf(Request.AgentReply(7, "", listOf("picture 1")), Request.TermPasteFile(8, "picture 1")), mac.requests.takeLast(2))
        assertEquals("""{"t":"agent_reply","pane":7,"text":"hi"}""", CoreJson.write(Request.AgentReply(7, "hi")))
        assertEquals("""{"t":"term_paste_file","pane":8,"file":"a"}""", CoreJson.write(Request.TermPasteFile(8, "a")))
    }

    @Test
    fun `no more than two are on their way at once, and one that is given up makes room`() = with { link ->
        val all = List(4) { async { link.upload(picture) } }
        pass(50)
        assertEquals(2, mac.uploading)
        all[0].cancel()
        pass(1)
        assertEquals(2, mac.uploading)
        pass(2_000)
        assertEquals(3, mac.uploads.size)
    }

    @Test
    fun `what the Mac says is told apart`() = with { link ->
        val said = mapOf(
            "Phones may not send pictures and files: turn on “Let phones send pictures and files” in the Phone panel on the Mac" to Why.Off,
            "this pane is kept on the Mac: a phone neither sees nor uses it" to Why.Kept,
            "the agent asks something now: answer that first" to Why.Asks,
            "this is not kept on the Mac any more: send it again" to Why.Gone,
            "there is no such upload any more: send the picture again" to Why.Gone,
            "the picture may be in the prompt of the agent, but was not sent: the agent asks something now: answer that first" to Why.MayBeThere,
            "something else is on its way to this agent: try again in a moment" to Why.Other,
        )
        for ((text, why) in said) {
            mac.refusal = CoreError(CoreError.REFUSED, text)
            assertEquals(text, why, why(link.reply(7, "", listOf("a"))))
        }
    }

    @Test
    fun `what went wrong with a file is not told of a picture`() = with { link ->
        mac.takes = { Answer.Failed(CoreError("not_sent", "the file is too large to send")) }
        val file = Upload(onPhone(10), "", "notes", Upload.Kind.Document)
        assertEquals("Couldn’t send the file: the file is too large to send.", link.upload(file).exceptionOrNull()?.message)
        assertEquals("Couldn’t send the picture: the file is too large to send.", link.upload(picture).exceptionOrNull()?.message)
        assertEquals("file" to "image", file.kind.id to picture.kind.id)
    }

    @Test
    fun `an answer that never came is not the same as a Mac that was away`() = with { link ->
        launch { mac.dead = true }
        pass(1)
        assertEquals(Why.MayBeThere, why(link.reply(7, "", listOf("a"))))
        mac.dead = false
        mac.vanish()
        pass(100)
        assertEquals(Why.Lost, why(link.reply(7, "", listOf("a"))))
        assertEquals(Why.Lost, why(link.upload(picture)))
    }
}
