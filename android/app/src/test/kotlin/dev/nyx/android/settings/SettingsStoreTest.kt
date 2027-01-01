package dev.nyx.android.settings

import android.content.Context
import androidx.core.content.edit
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SettingsStoreTest {
    @get:Rule
    val folder = TemporaryFolder()
    private lateinit var file: File

    @Before
    fun newFile() {
        file = File(folder.root, "settings.json")
    }

    private fun TestScope.store(scope: CoroutineScope = backgroundScope) =
        SettingsStore(file, CoroutineScope(scope.coroutineContext + UnconfinedTestDispatcher(testScheduler)), UnconfinedTestDispatcher(testScheduler))

    @Test
    fun `a new phone has the settings of the design`() = runTest {
        val settings = store().settings.value
        assertEquals(ThemeChoice.System, settings.theme)
        assertEquals(TerminalText(12.5f, TerminalColours.Dark, TerminalFont.JetBrainsMono), settings.terminal)
        assertEquals(Key.Standard, settings.keyRow.keys)
        assertTrue(settings.keyRow.repeatArrows)
        assertFalse(settings.keyRow.buzz)
        assertEquals(NotificationChoices(true, true, true, false, true, true, false), settings.notifications)
        assertEquals(LookRefresh.TwoSeconds, settings.lookRefresh)
        assertNull(settings.voiceLanguage)
        assertEquals(PaneSize.FitPhone, settings.paneSize)
        assertFalse(settings.askedToNotify)
    }

    @Test
    fun `everything comes back after a restart`() = runTest {
        val store = store()
        store.chooseTheme(ThemeChoice.Dark)
        store.changeTerminal { TerminalText(15f, TerminalColours.FollowTheme, TerminalFont.RobotoMono) }
        store.changeKeyRow { KeyRow(listOf(Key.Mic, Key.Esc, Key.CtrlC), repeatArrows = false, buzz = true) }
        store.changeNotifications { it.copy(finishes = false, longCommand = true, questionsOnLockScreen = true) }
        store.chooseVoiceLanguage("ja-JP")
        store.choosePaneSize(PaneSize.KeepMac)
        store.choosePaneText(7, PaneText(PaneText.Mode.Free, 8.5f))
        store.rememberAskedToNotify()

        assertEquals(store.settings.value, store().settings.value)
        assertEquals("ja-JP", store().settings.value.voiceLanguage)
        assertEquals(listOf(Key.Mic, Key.Esc, Key.CtrlC), store().settings.value.keyRow.keys)
    }

    @Test
    fun `every theme comes back after a restart`() = runTest {
        for (theme in ThemeChoice.entries) {
            store().chooseTheme(theme)
            assertEquals(theme, store().settings.value.theme)
        }
    }

    @Test
    fun `every font is kept by its name`() = runTest {
        for (font in TerminalFont.entries) {
            file.writeText("""{"terminal":{"font":"${font.name}"}}""")
            assertEquals(font, store().settings.value.terminal.font)
        }
    }

    @Test
    fun `the text of many panes is remembered, but not for ever`() = runTest {
        val store = store()
        for (pane in 1L..150L) store.choosePaneText(pane, PaneText(PaneText.Mode.Fit))
        store.choosePaneText(60, PaneText(PaneText.Mode.Readable))
        store.choosePaneText(151, PaneText(PaneText.Mode.Fit))
        val kept = store.settings.value.paneTexts
        assertEquals(100, kept.size)
        assertEquals(PaneText.Mode.Readable, kept.getValue(60).mode)
        assertFalse(51L in kept)
    }

    @Test
    fun `quick changes are written once, with the last value`() = runTest {
        val slow = SettingsStore(file, backgroundScope, StandardTestDispatcher(testScheduler))
        testScheduler.runCurrent()
        for (size in 20..36) slow.changeTerminal { it.copy(size = size / 2f) }
        testScheduler.runCurrent()
        assertEquals(18f, store().settings.value.terminal.size)
    }

    @Test
    fun `a broken file starts over`() = runTest {
        file.writeText("{ not json")
        assertEquals(Settings(), store().settings.value)
    }

    @Test
    fun `what a newer version wrote does not cost the rest`() = runTest {
        file.writeText(
            """{"theme":"Sepia","voiceLanguage":"de-DE","haptics":3,"keyRow":{"keys":["Tab","F1","Esc","Tab"]}}""",
        )
        val settings = store().settings.value
        assertEquals(ThemeChoice.System, settings.theme)
        assertEquals("de-DE", settings.voiceLanguage)
        assertEquals(listOf(Key.Tab, Key.Esc), settings.keyRow.keys)
    }

    @Test
    fun `the theme chosen in the first version is kept`() = runTest {
        val context = ApplicationProvider.getApplicationContext<Context>()
        context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit(commit = true) { putString("theme", "Dark") }
        assertEquals(ThemeChoice.Dark, SettingsStore.of(context, backgroundScope).settings.value.theme)
    }

    @Test
    fun `what a session was started with is remembered for each program`() = runTest {
        val choice = SessionChoice("codex", mapOf("claude" to SessionPicks("opus", "high"), "codex" to SessionPicks(mode = "never, read-only")))
        store().chooseSession(choice)
        assertEquals(choice, store().settings.value.newSession)
    }
}
