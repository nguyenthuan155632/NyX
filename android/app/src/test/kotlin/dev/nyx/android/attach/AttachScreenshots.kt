package dev.nyx.android.attach

import android.app.Application
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.agent.NewSession
import dev.nyx.android.agent.Page
import dev.nyx.android.agent.SINCE
import dev.nyx.android.agent.sessionLike
import dev.nyx.android.agent.view
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.Upload
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakePictures
import dev.nyx.android.link.fake.FakeUploadLink
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleTerminal
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.settle
import dev.nyx.android.screens.show
import dev.nyx.android.settings.PictureSize
import dev.nyx.android.settings.PictureSizeSheet
import dev.nyx.android.settings.Settings
import dev.nyx.android.terminal.FrameActions
import dev.nyx.android.terminal.FrameState
import dev.nyx.android.terminal.TerminalFrame
import dev.nyx.android.terminal.TerminalState
import dev.nyx.android.terminal.place
import dev.nyx.android.words.phoneWords
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper

@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE, application = Application::class)
class AttachScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val scope = CoroutineScope(Dispatchers.Main.immediate)
    private val mac = ScriptedUploads()
    private val files = PictureFiles(app)
    private val outbox = Outbox(scope, phoneWords(), FakeLink(scope), { mac }, Preparer(app, files, { PictureSize.Large }), files)
    private val outgoing =
        Outgoing(11, scope, phoneWords(), Attachments(scope, phoneWords(), { mac }, MutableStateFlow(true), Dispatchers.Main.immediate), { mac }, MutableStateFlow(false))
    private val attaching = Attaching(outgoing, outbox, takes = true)
    private val ready = view(AgentStatus.Finished, SampleConversation.edits)

    private fun ref(id: String) = PictureRef(id, id, PictureRef.Source.Prompt, 1290, 2796)

    /** As one of the sample, ready after [ms]. */
    private fun drawn(id: String, ms: Long = 0) = Source {
        delay(ms)
        Prepared(File.createTempFile("drawn", null).apply { writeBytes(ByteArray(400)) }, "image/png", id, FakePictures.draw(ref(id), 320).asImageBitmap())
    }

    private fun pass(ms: Long) = ShadowLooper.idleMainLooper(ms, TimeUnit.MILLISECONDS)

    private fun picture(name: String, keyboard: Int = 0, taps: List<String> = emptyList(), content: @Composable () -> Unit) {
        compose.show(theme == "dark", keyboard = keyboard, content = content)
        compose.settle()
        for (tap in taps) {
            compose.onNodeWithContentDescription(tap).performClick()
            compose.settle()
        }
        compose.mainClock.advanceTimeBy(600)
        capture("$name-$theme")
    }

    @Test
    fun sheet() = picture("attach-sheet") {
        Page(ready, attaching = attaching)
        PickingSheet(Picking({}, {}, {}), {})
    }

    @Test
    fun sheetWithFiles() = picture("attach-sheet-files") {
        Page(ready, attaching = attaching)
        PickingSheet(Picking({}, {}, {}, files = {}), {})
    }

    @Test
    fun sheetWithNewSession() = picture("attach-sheet-new-session") {
        Page(ready, attaching = attaching)
        PickingSheet(Picking({}, {}, {}, files = {}), {}, SessionRow(sessionLike(AgentInfo("Fable 5.2", "high", mode = "bypass permissions", cwd = "~/nyx"), null, phoneWords())) {})
    }

    @Test
    fun newSessionStarting() = picture("attach-new-session-starting") {
        Page(ready, attaching = attaching, newSession = NewSession(starting = true) {})
    }

    @Test
    fun files() {
        outgoing.add(listOf(document("quarterly-figures-of-the-api-server-2026.csv", 48_000), drawn("a"), document("trace.zip", 3_600_000)))
        outgoing.draft.text = "Which of these requests are slow?"
        mac.stuck = "trace.zip" to 2
        pass(1_000)
        picture("attach-files", keyboard = 300) { Page(ready, attaching = Attaching(outgoing, outbox, takes = true, files = true)) }
    }

    @Test
    fun fileTooLarge() {
        val large = object : Source {
            override val kind get() = Upload.Kind.Document
            override suspend fun read(): Prepared = throw Unfit("This file is too large: the Mac takes up to 32 MB.", name = "recording.mov")
        }
        outgoing.add(listOf(large))
        pass(100)
        picture("attach-file-too-large") { Page(ready, attaching = Attaching(outgoing, outbox, takes = true, files = true)) }
    }

    @Test
    fun restarted() {
        outgoing.runs("a")
        outgoing.add(listOf(drawn("a")))
        outgoing.draft.text = "Why is this so slow since yesterday?"
        outgoing.runs("b")
        pass(100)
        picture("attach-restarted") { Page(ready, attaching = attaching) }
    }

    @Test
    fun filesSent() = picture("attach-files-sent") {
        val figures = SentFile("quarterly-figures-of-the-api-server-2026.csv", 48_000)
        val prompts = listOf(
            AgentItem.Prompt("one", "Which of these requests are slow?", files = listOf(figures, SentFile("trace.zip", 3_600_000))),
            AgentItem.Message("two", "The three to `/session` take 4 s each."),
            AgentItem.Prompt("three", "", files = listOf(SentFile("notes.txt", 312))),
        )
        Page(view(AgentStatus.Working("Reading notes.txt"), prompts), attaching = attaching)
    }

    @Test
    fun shareFiles() = picture("attach-share-files") {
        SharedFilesSheet(2, false, Reach.Takes, placesFor(SampleWorkspace.quiet(SINCE), 2, agents = true), {}, {})
    }

    @Test
    fun shareOldMac() = picture("attach-share-old-mac") { SharedFilesSheet(1, false, Reach.TakesPictures, emptyList(), {}, {}) }

    @Test
    fun terminalSendingFile() = terminal(
        "attach-terminal-file",
        PastingState(Attached(1, Attached.State.Sending(0.6f), kind = Upload.Kind.Document, name = "trace.zip", size = 3_600_000), null),
    )

    @Test
    fun uploading() {
        outgoing.add(listOf(drawn("a"), drawn("b"), drawn("c"), drawn("d", ms = 10_000)))
        outgoing.draft.text = "The button moved on the narrow screen. Compare these."
        mac.stuck = "c" to 3
        pass(1_000)
        picture("attach-uploading", keyboard = 300) { Page(ready, attaching = attaching) }
    }

    @Test
    fun switchedOff() {
        mac.uploadFails += Why.Off
        val said = object : dev.nyx.android.link.UploadLink by mac {
            override suspend fun upload(what: dev.nyx.android.link.Upload, onSent: (Int) -> Unit) =
                Result.failure<String>(dev.nyx.android.link.NotTaken(Why.Off, FakeUploadLink.OFF))
        }
        val out = Outgoing(11, scope, phoneWords(), Attachments(scope, phoneWords(), { said }, MutableStateFlow(true), Dispatchers.Main.immediate), { said }, MutableStateFlow(false))
        out.add(listOf(drawn("a")))
        out.draft.text = "What is wrong here?"
        pass(100)
        picture("attach-switched-off") { Page(ready, attaching = Attaching(out, outbox, takes = true)) }
    }

    @Test
    fun asks() {
        outgoing.add(listOf(drawn("a")))
        outgoing.draft.text = "Like in this one"
        pass(1_000)
        outgoing.send(asks = true)
        val asking = view(AgentStatus.Waiting, SampleConversation.edits, SampleConversation.choice(SINCE))
        compose.show(theme == "dark") { Page(asking, attaching = attaching) }
        compose.settle()
        compose.mainClock.advanceTimeBy(800)
        compose.onNodeWithText("Reply with something else").performClick()
        compose.settle()
        capture("attach-asks-$theme")
    }

    @Test
    fun mayBeThere() {
        val said = FakeUploadLink.MAY_BE_THERE
        compose.show(theme == "dark") {
            androidx.compose.foundation.layout.Column {
                AttachNote(Note.MayBeThere(said), NoteActions({}, {}, {}, {}))
            }
        }
        compose.settle()
        capture("attach-may-be-there-$theme")
    }

    @Test
    fun sent() = picture("attach-sent") {
        val prompt = AgentItem.Prompt("sent", "[Image #1] The button moved on the narrow screen.", listOf(ref("a")))
        Page(view(AgentStatus.Working("Looking at the picture"), SampleConversation.edits + prompt), attaching = attaching)
    }

    private fun terminal(name: String, pasting: PastingState?) {
        val state = FrameState(
            SampleWorkspace.quiet(SINCE).place(1, 12).let { SampleWorkspace.quiet(SINCE).place(2, 21).takeIf { p -> p.current != null } ?: it },
            TermStatus.Live,
            TerminalState(null, SampleTerminal.screen(SampleTerminal.shell)),
            Settings(),
            pasting = pasting,
        )
        picture(name) { MainFrame(null, 0, {}) { TerminalFrame(state, FrameActions(picture = {})) } }
    }

    @Test
    fun terminalKey() = terminal("attach-terminal", null)

    @Test
    fun terminalSending() {
        val thumb = FakePictures.draw(ref("a"), 320).asImageBitmap()
        terminal("attach-terminal-sending", PastingState(Attached(1, Attached.State.Sending(0.6f), thumb), null))
    }

    @Test
    fun shareSheet() = picture("attach-share") {
        SharedFilesSheet(1, true, Reach.Takes, placesFor(SampleWorkspace.quiet(SINCE), 1, agents = true), {}, {})
    }

    @Test
    fun sizeSheet() = picture("settings-picture-size") { PictureSizeSheet(PictureSize.Large, {}, {}) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
