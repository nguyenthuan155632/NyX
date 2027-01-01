package dev.nyx.android.home.tabs

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.fake.changeTab
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.show
import dev.nyx.android.settings.SessionChoice
import dev.nyx.android.settings.SessionPicks
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

/** The menu of a tab, and the sheets that it and the tabs open. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class TabsScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val options = SessionOptions(
        listOf("~/code/api-server", "~/code/web", "~/code/infra").map { SessionFolder(it, it) },
        listOf(
            SessionProgram("shell"),
            SessionProgram(
                "claude",
                listOf(SessionModel("o", "Opus 5.6 (1M context)"), SessionModel("s", "Sonnet 5.6")),
                listOf("low", "medium", "high"),
                listOf("default", "plan"),
            ),
            SessionProgram("codex"),
        ),
    )

    private fun picture(name: String, fontScale: Float = 1f, before: () -> Unit = {}, content: @Composable () -> Unit) {
        compose.show(dark = theme == "dark", fontScale, content = content)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        before()
        compose.waitForIdle()
        capture("$name-$theme")
    }

    @Composable
    private fun Home() = MainFrame(Destination.Workspace, 0, {}) { bottom ->
        val menu = TabMenuActions({}, {}, {}, { _, _ -> })
        WorkspaceScreen(
            macName = "MacBook Pro",
            online = true,
            workspace = SampleWorkspace.quiet(NOW).let { all -> all.changeTab(all.windows.first().tabs.first().id) { it.copy(named = true) } },
            now = NOW,
            bottom = bottom,
            actions = HomeActions({ _, _, _ -> }, {}, {}, {}, { _, _, _ -> }, split = {}, answers = { Nobody }, newSession = {}, tabMenu = menu),
            lastSeen = NOW - 60,
        )
    }

    private fun open() = compose.onNodeWithContentDescription("More for ${SampleWorkspace.quiet(NOW).windows.first().tabs.first().title}").performClick().let {}

    @Test
    fun home() = picture("tabs-home") { Home() }

    @Test
    fun homeLargeFont() = picture("tabs-home-large-font", fontScale = 2f) { Home() }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun homeOnATablet() = picture("tablet-tabs-home") { Home() }

    @Test
    fun menu() = picture("tabs-menu", before = ::open) { Home() }

    private fun sheet(name: String, last: SessionChoice = SessionChoice(), read: Loaded<SessionOptions> = Loaded.Ready(options), refused: String? = null, fontScale: Float = 1f, before: () -> Unit = {}) =
        picture(name, fontScale, before) {
            NewSessionSheet(SessionPlace(1, "~/code/web"), SessionState(read, last, starting = false, refused, online = true), SessionSheetActions({}, {}, {}, {}, {}))
        }

    private val chosen = SessionChoice("claude", mapOf("claude" to SessionPicks("o", "high", "plan")))

    @Test
    fun newSession() = sheet("new-session", chosen, before = { compose.onNodeWithContentDescription("Describe a task").performTextInput("Find the slow query on the orders page and fix it.") })

    @Test
    fun newSessionRefused() = sheet("new-session-refused", refused = "Couldn’t start a new session: this folder is not open on the Mac any more.")

    @Test
    fun newShell() = sheet("new-session-shell", SessionChoice("shell"))

    @Test
    fun model() = sheet("new-session-model", chosen, before = { compose.onNodeWithText("Model").performClick() })

    @Test
    fun newSessionLargeFont() = sheet("new-session-large-font", chosen, fontScale = 2f)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun newSessionInLandscape() = sheet("landscape-new-session", chosen)

    @Test
    fun noOptions() = sheet("new-session-not-read", read = Loaded.Failed("Couldn’t read what a session can be started with: the connection was lost."))

    @Test
    fun rename() = picture("tabs-rename") { RenameSheet("api-server", null, online = true, busy = false, refused = null, {}, {}) }

    @Test
    fun close() = picture("tabs-close") {
        CloseTabSheet("api-server", TabClosing.Running(listOf("pnpm dev", "claude"), 1), changed = false, online = true, busy = false, refused = null, {}, {})
    }

    @Test
    fun closeAgain() = picture("tabs-close-again") {
        CloseTabSheet("api-server", TabClosing.Running(listOf("vim")), changed = true, online = true, busy = false, refused = null, {}, {})
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

private object Nobody : AskAnswers {
    override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
}
