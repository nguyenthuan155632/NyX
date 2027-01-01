package dev.nyx.android.screens

import android.content.Context
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.R
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.TermClip
import dev.nyx.android.link.TermLeftOut
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.fake.FakePictures
import dev.nyx.android.link.fake.SampleTerminal
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.settings.Settings as Chosen
import dev.nyx.android.settings.PaneText
import dev.nyx.android.settings.TerminalColours
import dev.nyx.android.settings.TerminalText
import dev.nyx.android.terminal.Around
import dev.nyx.android.terminal.ClosePaneSheet
import dev.nyx.android.terminal.FrameActions
import dev.nyx.android.terminal.FrameState
import dev.nyx.android.terminal.HeldKeys
import dev.nyx.android.terminal.PaneActions
import dev.nyx.android.terminal.PanesSheet
import dev.nyx.android.terminal.Selection
import dev.nyx.android.terminal.Spot
import dev.nyx.android.terminal.TerminalFrame
import dev.nyx.android.terminal.TerminalPlace
import dev.nyx.android.terminal.TerminalState
import dev.nyx.android.terminal.pictures.PaneShots
import dev.nyx.android.terminal.pictures.ShotMemory
import dev.nyx.android.terminal.place
import dev.nyx.android.voice.MicrophoneDenied
import dev.nyx.android.voice.SpeechState
import dev.nyx.android.voice.VoiceActions
import dev.nyx.android.voice.VoiceContent
import dev.nyx.android.voice.spokenToTyped
import java.util.Calendar
import kotlinx.coroutines.awaitCancellation
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L
private const val SHELL = 13L
private const val SERVER = 12L

/** What the keyboard of the design takes of the screen. */
private const val KEYBOARD = 238

/** The pictures carry the names of the files in design/android. The light ones have the dark terminal of the design. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class TerminalScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val likeTheApp = Chosen(terminal = TerminalText(colours = TerminalColours.FollowTheme))
    private var actions = FrameActions(conversation = {})
    private val workspace = SampleWorkspace.quiet(NOW)
    private val shell = SampleTerminal.screen(SampleTerminal.shell)

    private fun frame(
        name: String,
        screen: TermScreen? = shell,
        pane: Long = SHELL,
        status: TermStatus = TermStatus.Live,
        settings: Chosen = Chosen(),
        held: HeldKeys = HeldKeys(),
        pinching: Float? = null,
        selection: Selection? = null,
        keyboard: Int = 0,
        fontScale: Float = 1f,
        width: PaneText? = null,
        place: TerminalPlace? = null,
    ) {
        val terminal = TerminalState(null, screen).also {
            it.selection = selection
            it.keepsSize = width != null
        }
        val state = FrameState(place ?: workspace.place(1, pane), status, terminal, settings, held, pinching, width = width)
        compose.show(theme == "dark", fontScale, keyboard = keyboard) {
            MainFrame(null, 0, {}) { TerminalFrame(state, actions) }
        }
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        capture("$name-$theme")
    }

    @Test
    fun withKeyboard() = frame("terminal-with-keyboard", keyboard = KEYBOARD)

    /** The last key then brings the keyboard back instead of putting it away. */
    @Test
    fun withoutKeyboard() = frame("terminal-without-keyboard")

    @Test
    fun likeTheApp() = frame("terminal-in-the-app-colours", settings = likeTheApp, keyboard = KEYBOARD)

    @Test
    fun ctrlHeld() = frame(
        "terminal-ctrl-held",
        screen = SampleTerminal.screen(SampleTerminal.devServer, prompt = ""),
        pane = SERVER,
        settings = Chosen(terminal = TerminalText(13.5f)),
        held = HeldKeys().tapCtrl(0),
        keyboard = KEYBOARD,
    )

    @Test
    fun ctrlLocked() = frame("terminal-ctrl-locked", held = HeldKeys().tapCtrl(0).tapCtrl(100))

    @Test
    fun pinch() = frame(
        "terminal-pinch-to-resize-text",
        screen = SampleTerminal.screen(SampleTerminal.shellLong),
        pinching = 13.5f,
    )

    @Test
    fun select() = frame("select-and-copy", selection = Selection(Spot(5, 3), Spot(7, 29)))

    @Test
    fun scrolledUp() {
        val terminal = TerminalState(null, shell.copy(historySize = 40))
        val state = FrameState(workspace.place(1, SHELL), TermStatus.Live, terminal, likeTheApp)
        compose.show(theme == "dark") { MainFrame(null, 0, {}) { TerminalFrame(state, actions) } }
        compose.mainClock.advanceTimeByFrame()
        compose.runOnIdle { terminal.scrollBy(200f) }
        compose.waitForIdle()
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        compose.waitForIdle()
        capture("terminal-scrolled-up-$theme")
    }

    @Test
    fun pictures() = inlaid("terminal-pictures")

    /** Before they were read. */
    @Test
    fun picturesComing() = inlaid("terminal-pictures-coming", read = false)

    @Test
    fun picturesInTheAppColours() = inlaid("terminal-pictures-in-the-app-colours", settings = likeTheApp)

    @Test
    fun picturesLarge() = inlaid("terminal-pictures-large", settings = Chosen(terminal = TerminalText(18f)), width = PaneText(PaneText.Mode.Free, 18f))

    @Test
    fun picturesFit() = inlaid("terminal-pictures-fit", width = PaneText(PaneText.Mode.Fit), cols = 120)

    /** One behind the text, one over it that is cut, and more than were told of. */
    @Test
    fun picturesLayered() = inlaid("terminal-pictures-layered") { screen ->
        val (page, phone) = screen.pictures
        screen.copy(
            pictures = listOf(
                page.copy(row = 11, col = 0, rows = 8, cols = 46, z = -1, fill = true),
                page,
                phone.copy(clip = TermClip(phone.row, phone.col, 4, phone.cols)),
            ),
            picturesLeftOut = TermLeftOut(104, 19, 3),
        )
    }

    private fun inlaid(
        name: String,
        settings: Chosen = Chosen(),
        width: PaneText? = null,
        cols: Int = 51,
        read: Boolean = true,
        change: (TermScreen) -> TermScreen = { it },
    ) {
        val memory = ShotMemory()
        if (read) for (one in SampleTerminal.pictures) {
            memory.put(one.id, ShotMemory.Kept(FakePictures.draw(PictureRef(one.id, width = one.width, height = one.height), 640), 2048))
        }
        val lines = SampleTerminal.agentPane
        val row = lines.indexOf(SampleTerminal.frame)
        val screen = SampleTerminal.screen(lines, prompt = null, cols = cols).copy(pictures = SampleTerminal.pictures.map { it.copy(row = it.row + row) })
        val terminal = TerminalState(null, change(screen), PaneShots(memory) { _, _ -> awaitCancellation() }).also { it.keepsSize = width != null }
        val state = FrameState(workspace.place(1, SHELL), TermStatus.Live, terminal, settings, width = width)
        compose.show(theme == "dark") { MainFrame(null, 0, {}) { TerminalFrame(state, actions) } }
        repeat(4) { compose.mainClock.advanceTimeByFrame() }
        capture("$name-$theme")
    }

    @Test
    fun wideReadable() = wide("terminal-wide-readable", PaneText.Mode.Readable)

    @Test
    fun wideFit() = wide("terminal-wide-fit", PaneText.Mode.Fit)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun wideReadableLandscape() = wide("landscape-terminal-wide-readable", PaneText.Mode.Readable)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun wideFitLandscape() = wide("landscape-terminal-wide-fit", PaneText.Mode.Fit)

    /** A pane of 180 columns, just moved back to its left edge, so that the bar shows. */
    private fun wide(name: String, mode: PaneText.Mode) {
        val terminal = TerminalState(null, SampleTerminal.wide()).also { it.keepsSize = true }
        val state = FrameState(workspace.place(1, SHELL), TermStatus.Live, terminal, Chosen(), width = PaneText(mode))
        compose.show(theme == "dark") { MainFrame(null, 0, {}) { TerminalFrame(state, actions) } }
        repeat(4) { compose.mainClock.advanceTimeByFrame() }
        compose.runOnIdle { terminal.panBy(20_000f) }
        repeat(2) { compose.mainClock.advanceTimeByFrame() }
        compose.runOnIdle { terminal.panBy(-120f) }
        repeat(2) { compose.mainClock.advanceTimeByFrame() }
        compose.runOnIdle { terminal.panBy(120f) }
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        capture("$name-$theme")
    }

    @Test
    fun paneClosed() = frame("terminal-empty-pane-was-closed", status = TermStatus.Closed)

    @Test
    fun opening() = frame("terminal-loading-opening", screen = null, status = TermStatus.Opening)

    @Test
    fun shellDidNotStart() = frame(
        "terminal-error-shell-didn-t-start",
        screen = SampleTerminal.screen(SampleTerminal.failed, prompt = null),
        status = TermStatus.Failed("The shell stopped with code 127."),
        settings = Chosen(terminal = TerminalText(13.5f)),
    )

    @Test
    fun readOnly() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        Settings.System.putString(context.contentResolver, Settings.System.TIME_12_24, "24")
        val at = Calendar.getInstance().apply { set(2026, 0, 5, 14, 32, 0) }.timeInMillis / 1000
        frame("terminal-disconnected-read-only", status = TermStatus.ReadOnly(at))
    }

    @Test
    fun openedWithoutTheMac() {
        frame("terminal-never-read", screen = null, status = TermStatus.ReadOnly(1_800_000_000))
        compose.onNodeWithText("Nothing to show yet").assertExists()
        compose.onNodeWithText("This is how it was", substring = true).assertDoesNotExist()
        compose.onNodeWithText("You can read and copy", substring = true).assertDoesNotExist()
    }

    @Test
    fun aWebPageLeadsToTheEye() {
        val page = workspace.place(2, SampleWorkspace.WEB_PAGE)
        actions = FrameActions(conversation = {}, look = {})
        frame("terminal-is-web", screen = null, place = page)
        compose.onNodeWithText("Tap the eye above to look at it here.").assertExists()
    }

    @Test
    fun aWebPageThatCannotBeLookedAt() {
        frame("terminal-is-web-only-there", screen = null, place = workspace.place(2, SampleWorkspace.WEB_PAGE))
        compose.onNodeWithText("You can see it in NyX on your Mac.").assertExists()
    }

    @Test
    fun styles() = frame("terminal-styles", screen = SampleTerminal.screen(SampleTerminal.styles), settings = Chosen(terminal = TerminalText(14f, TerminalColours.FollowTheme)))

    @Test
    fun prompts() = frame("terminal-prompts", screen = SampleTerminal.screen(SampleTerminal.prompts, "❯ "), settings = likeTheApp)

    @Test
    fun promptsLarge() = frame("terminal-prompts-large", screen = SampleTerminal.screen(SampleTerminal.prompts, "❯ "), settings = Chosen(terminal = TerminalText(17f, TerminalColours.FollowTheme)))

    @Test
    fun agent() = frame("terminal-agent", screen = SampleTerminal.screen(SampleTerminal.agentPane, null), settings = likeTheApp, pane = 11)

    @Test
    fun largeFont() = frame("terminal-large-font", fontScale = 2f)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = frame("landscape-terminal", screen = SampleTerminal.screen(SampleTerminal.shellShort))

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = frame("terminal-tablet")

    /** The keys end where the destinations begin, and the keyboard covers no more than it has to. */
    @Test
    fun aboveTheDestinations() {
        val state = FrameState(workspace.place(1, SHELL), TermStatus.Live, TerminalState(null, shell), Chosen(), around = Around.Beside)
        compose.show(theme == "dark", keyboard = KEYBOARD) {
            MainFrame(Destination.Workspace, 0, {}) { TerminalFrame(state, actions) }
        }
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        val height = compose.onAllNodes(isRoot())[0].fetchSemanticsNode().size.height
        val keys = compose.onNodeWithContentDescription("Dash").fetchSemanticsNode().boundsInRoot.bottom
        assertEquals("the padding of the keys and then the keyboard", (height - (KEYBOARD + 8) * 2).toFloat(), keys, 2f)
        capture("terminal-above-the-destinations-$theme")
    }

    @Test
    fun panes() = sheet("pane-switcher-and-actions") {
        PanesSheet(workspace.place(1, SHELL), NOW, true, PaneActions({}, {}, {}, {})) {}
    }

    @Test
    fun closeAsks() = sheet("terminal-close-asks") {
        ClosePaneSheet("dev server", CloseAnswer.Running("pnpm dev").command, changed = false, {}, {})
    }

    @Test
    fun closeAsksAgain() = sheet("terminal-close-asks-again") { ClosePaneSheet("dev server", "vim", changed = true, {}, {}) }

    @Test
    fun voice() = sheet("voice-typing-listening") {
        VoiceSample(SpeechState(SpeechState.Phase.Listening, "git commit dash m “refresh the token before it expires”", levels))
    }

    @Test
    fun voiceNothingHeard() = sheet("voice-typing-nothing-heard") { VoiceSample(SpeechState(SpeechState.Phase.NothingHeard)) }

    @Test
    fun voiceVietnamese() = sheet("voice-typing-vietnamese") {
        VoiceSample(SpeechState(SpeechState.Phase.Listening, "Sửa lỗi đăng nhập hết hạn rồi chạy lại các bài kiểm tra", levels), "Vietnamese (VN)")
    }

    @Test
    fun voiceLanguageMissing() = sheet("voice-typing-language-missing") {
        VoiceSample(SpeechState(SpeechState.Phase.Failed, why = SpeechState.Why.Language), "Vietnamese (VN)")
    }

    @Test
    fun voiceStopped() = sheet("voice-typing-stopped") {
        VoiceSample(SpeechState(SpeechState.Phase.Heard, "git status", why = SpeechState.Why.Quiet))
    }

    @Test
    fun voiceDenied() = sheet("voice-typing-denied") {
        NyxSheet({}, dims = false) { MicrophoneDenied({}, {}) }
    }

    /** The clock runs by itself here: a sheet needs its window laid out before it slides in. */
    private fun sheet(name: String, content: @Composable () -> Unit) {
        val state = FrameState(
            workspace.place(1, SHELL),
            TermStatus.Live,
            TerminalState(null, shell),
            Chosen(),
        )
        compose.show(theme == "dark") {
            MainFrame(null, 0, {}) { TerminalFrame(state, actions) }
            content()
        }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        capture("$name-$theme")
    }

    companion object {
        /** The heights of the bars in the design, less the 6 that silence has. */
        private val levels = listOf(
            8, 14, 26, 40, 30, 52, 64, 44, 58, 36, 48, 60, 38, 24, 42, 54, 30, 20, 34, 46, 28, 16, 24, 12, 8, 18, 10, 6,
        ).map { (it - 6) / 58f }

        @Composable
        private fun VoiceSample(state: SpeechState, tongue: String = "English (US)") = NyxSheet({}, dims = false) {
            VoiceContent(
                state,
                tongue,
                if (tongue.startsWith("English")) ::spokenToTyped else null,
                R.string.voice_say,
                "Type it",
                "It is typed, not run. Press ↵ yourself.",
                VoiceActions(),
            )
        }

        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
