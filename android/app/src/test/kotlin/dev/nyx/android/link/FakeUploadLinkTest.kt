package dev.nyx.android.link

import android.app.Application
import dev.nyx.android.attach.onPhone
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeAlbum
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeTerminalLink
import dev.nyx.android.link.fake.FakeUploadLink
import dev.nyx.android.link.fake.FakeUploadLink.Hitch
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FakeUploadLinkTest {
    private val picture = Upload(onPhone(800), "image/png", "sketch")

    private fun play(scene: FakeLink.Scene, test: suspend TestScope.(FakeUploadLink, AgentSession, AgentLink) -> Unit) = runTest {
        val link = FakeLink(backgroundScope)
        link.show(scene)
        val album = FakeAlbum()
        val agents = FakeAgentLink(backgroundScope, link, album)
        val session = agents.open(11)
        advanceTimeBy(FakeAgentSession.READ_MS + 1)
        test(FakeUploadLink(link, album, agents, FakeTerminalLink(backgroundScope, link, edit = {})), session, agents)
    }

    private fun why(result: Result<*>) = (result.exceptionOrNull() as NotTaken).why

    @Test
    fun `a picture is sent and shows up in the conversation`() = play(FakeLink.Scene.NothingWaiting) { uploads, session, agents ->
        val sent = mutableListOf<Int>()
        val word = uploads.upload(picture) { sent += it }.getOrThrow()
        assertEquals(800, sent.last())
        assertTrue(sent.size > 5)
        uploads.reply(11, "look", listOf(word)).getOrThrow()
        val prompt = session.items.value.last { it is AgentItem.Prompt } as AgentItem.Prompt
        assertEquals("[Image #1] look", prompt.text)
        val shown = agents.picture(11, prompt.id, prompt.pictures.single().id, 100)
        assertTrue((shown as Loaded.Ready).value.bytes.contentEquals(picture.file.readBytes()))
    }

    @Test
    fun `another file is a name and a size in the conversation`() = play(FakeLink.Scene.NothingWaiting) { uploads, session, _ ->
        val word = uploads.upload(Upload(onPhone(300), "text/plain", "notes.txt", Upload.Kind.Document)).getOrThrow()
        uploads.reply(11, "", listOf(word)).getOrThrow()
        val prompt = session.items.value.last { it is AgentItem.Prompt } as AgentItem.Prompt
        assertEquals(listOf(SentFile("notes.txt", 300)), prompt.files)
        assertTrue(prompt.text.isEmpty() && prompt.pictures.isEmpty())
    }

    @Test
    fun `an agent that asks takes none, and a hitch comes once`() = play(FakeLink.Scene.AgentWaiting) { uploads, _, _ ->
        uploads.next = Hitch.SwitchedOff
        assertEquals(Why.Off, why(uploads.upload(picture)))
        val word = uploads.upload(picture).getOrThrow()
        assertEquals(Why.Asks, why(uploads.reply(11, "", listOf(word))))
        uploads.next = Hitch.Forgotten
        assertEquals(Why.Gone, why(uploads.paste(31, word)))
        uploads.paste(31, word).getOrThrow()
    }
}
