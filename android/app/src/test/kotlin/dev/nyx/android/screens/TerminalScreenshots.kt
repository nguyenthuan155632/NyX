package dev.nyx.android.screens

import android.content.Context
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.fake.SampleTerminal
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.main.MainFrame
import dev.nyx.android.terminal.ClosePaneSheet
import dev.nyx.android.terminal.FrameActions
import dev.nyx.android.terminal.FrameState
import dev.nyx.android.terminal.HeldKeys
import dev.nyx.android.terminal.PaneActions
import dev.nyx.android.terminal.PanesSheet
import dev.nyx.android.terminal.Selection
import dev.nyx.android.terminal.Spot
import dev.nyx.android.terminal.TerminalColors
import dev.nyx.android.terminal.TerminalFrame
import dev.nyx.android.terminal.TerminalSettings
import dev.nyx.android.terminal.TerminalState
import dev.nyx.android.terminal.place
import dev.nyx.android.voice.CardSheet
import dev.nyx.android.voice.MicrophoneDenied
import dev.nyx.android.voice.SpeechState
import dev.nyx.android.voice.VoiceContent
import dev.nyx.android.voice.spokenToTyped
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config
import java.util.Calendar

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

    private val workspace = SampleWorkspace.quiet(NOW)
    private val shell = SampleTerminal.screen(SampleTerminal.shell)

    private fun frame(
        name: String,
        screen: TermScreen? = shell,
        pane: Long = SHELL,
        status: TermStatus = TermStatus.Live,
        settings: TerminalSettings = TerminalSettings(colors = TerminalColors.AlwaysDark),
        held: HeldKeys = HeldKeys(),
        pinching: Float? = null,
        selection: Selection? = null,
        keyboard: Int = 0,
        fontScale: Float = 1f,
    ) {
        val terminal = TerminalState(null, screen).also { it.selection = selection }
        val state = FrameState(workspace.place(1, 1, pane), status, terminal, settings, held, pinching)
        compose.show(theme == "dark", fontScale, keyboard) {
            MainFrame(null, 0, {}) { TerminalFrame(state, FrameActions()) }
        }
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        capture("$name-$theme")
    }

    @Test
    fun withKeyboard() = frame("terminal-with-keyboard", keyboard = KEYBOARD)

    @Test
    fun likeTheApp() = frame("terminal-in-the-app-colours", settings = TerminalSettings(), keyboard = KEYBOARD)

    @Test
    fun ctrlHeld() = frame(
        "terminal-ctrl-held",
        screen = SampleTerminal.screen(SampleTerminal.devServer, prompt = ""),
        pane = SERVER,
        settings = TerminalSettings(textSize = 13.5f, colors = TerminalColors.AlwaysDark),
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
        val state = FrameState(workspace.place(1, 1, SHELL), TermStatus.Live, terminal, TerminalSettings())
        compose.show(theme == "dark") { MainFrame(null, 0, {}) { TerminalFrame(state, FrameActions()) } }
        compose.mainClock.advanceTimeByFrame()
        compose.runOnIdle { terminal.scrollBy(200f) }
        compose.waitForIdle()
        repeat(3) { compose.mainClock.advanceTimeByFrame() }
        compose.waitForIdle()
        capture("terminal-scrolled-up-$theme")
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
        settings = TerminalSettings(textSize = 13.5f, colors = TerminalColors.AlwaysDark),
    )

    @Test
    fun readOnly() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        Settings.System.putString(context.contentResolver, Settings.System.TIME_12_24, "24")
        val at = Calendar.getInstance().apply { set(2026, 0, 5, 14, 32, 0) }.timeInMillis / 1000
        frame("terminal-disconnected-read-only", status = TermStatus.ReadOnly(at))
    }

    @Test
    fun styles() = frame("terminal-styles", screen = SampleTerminal.screen(SampleTerminal.styles), settings = TerminalSettings(textSize = 14f))

    @Test
    fun agent() = frame("terminal-agent", screen = SampleTerminal.screen(SampleTerminal.agentPane, null), settings = TerminalSettings(), pane = 11)

    @Test
    fun largeFont() = frame("terminal-large-font", fontScale = 2f)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = frame("landscape-terminal", screen = SampleTerminal.screen(SampleTerminal.shellShort))

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = frame("terminal-tablet")

    @Test
    fun panes() = sheet("pane-switcher-and-actions") {
        PanesSheet(workspace.place(1, 1, SHELL), NOW, true, PaneActions({}, {}, {}, {})) {}
    }

    @Test
    fun closeAsks() = sheet("terminal-close-asks") {
        ClosePaneSheet("dev server", CloseAnswer.Running("pnpm dev").command, {}, {})
    }

    @Test
    fun voice() = sheet("voice-typing-listening") {
        VoiceSample(SpeechState(SpeechState.Phase.Listening, "git commit dash m “refresh the token before it expires”", levels))
    }

    @Test
    fun voiceNothingHeard() = sheet("voice-typing-nothing-heard") { VoiceSample(SpeechState(SpeechState.Phase.NothingHeard)) }

    @Test
    fun voiceDenied() = sheet("voice-typing-denied") {
        CardSheet({}, dims = false) { MicrophoneDenied({}, {}) }
    }

    /** The clock runs by itself here: a sheet needs its window laid out before it slides in. */
    private fun sheet(name: String, content: @Composable () -> Unit) {
        val state = FrameState(
            workspace.place(1, 1, SHELL),
            TermStatus.Live,
            TerminalState(null, shell),
            TerminalSettings(colors = TerminalColors.AlwaysDark),
        )
        compose.show(theme == "dark") {
            MainFrame(null, 0, {}) { TerminalFrame(state, FrameActions()) }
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
        private fun VoiceSample(state: SpeechState) = CardSheet({}, dims = false) {
            VoiceContent(state, "English (US)", ::spokenToTyped, "Type it", "It is typed, not run. Press ↵ yourself.", {}, {}, {})
        }

        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
