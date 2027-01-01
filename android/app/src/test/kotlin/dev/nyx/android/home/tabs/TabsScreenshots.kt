package dev.nyx.android.home.tabs

import androidx.compose.foundation.layout.ColumnScope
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
import org.robolectric.RuntimeEnvironment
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
        // Of the device and not of the content: a sheet is a window of its own.
        RuntimeEnvironment.setFontScale(fontScale)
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

    private fun sheet(name: String, last: SessionChoice = SessionChoice(), read: Loaded<SessionOptions> = Loaded.Ready(options), refused: String? = null, unread: String? = null, fontScale: Float = 1f, before: () -> Unit = {}, projects: (@Composable ColumnScope.() -> Unit)? = null) =
        picture(name, fontScale, before) {
            NewSessionSheet(SessionPlace(1, "~/code/web"), SessionState(read, last, starting = false, refused, online = true, unread = unread), SessionSheetActions({}, {}, {}, {}, {}), projects)
        }

    private val chosen = SessionChoice("claude", mapOf("claude" to SessionPicks("o", "high", "plan")))

    @Test
    fun newSession() = sheet("new-session", chosen, before = { compose.onNodeWithContentDescription("Describe a task").performTextInput("Find the slow query on the orders page and fix it.") })

    @Test
    fun newSessionRefused() = sheet("new-session-refused", refused = "Couldn’t start a new session: this folder is not offered any more: choose another one.")

    @Test
    fun newShell() = sheet("new-session-shell", SessionChoice("shell"))

    @Test
    fun model() = sheet("new-session-model", chosen, before = { compose.onNodeWithText("Model").performClick() })

    /** As on a Mac with two folders with projects. */
    private val much = SessionOptions(
        options.folders.map { it.copy(open = true) } + List(48) {
            val name = listOf("atlas", "billing", "checkout", "design-system", "gateway", "ledger", "orders", "storefront")[it % 8] + if (it < 8) "" else "-${it / 8 + 1}"
            SessionFolder("$it", "~/workspaces/$name", used = if (it == 6) 1_799_000_000 else null)
        },
        options.programs.map { program ->
            val ids = listOf("opus" to "Opus (latest)", "sonnet" to "Sonnet (latest)", "haiku" to "Haiku (latest)", "opusplan" to "Opus to plan, Sonnet to work") +
                List(20) { "claude-opus-5-$it[1m]" to "Opus 5.$it (1M context)" }
            if (program.program == "claude") program.copy(models = ids.map { (id, name) -> SessionModel(id, name) }) else program
        },
    )

    private fun tap(text: String) = compose.onNodeWithText(text).performClick().let {}

    private fun search(field: String, text: String) = compose.onNodeWithContentDescription(field).performTextInput(text)

    @Test
    fun folders() = sheet("new-session-folders", chosen, Loaded.Ready(much), before = { tap("Folder") }) {}

    @Test
    fun foldersLargeFont() = sheet("new-session-folders-large-font", chosen, Loaded.Ready(much), fontScale = 2f, before = { tap("Folder") }) {}

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun foldersInLandscape() = sheet("landscape-new-session-folders", chosen, Loaded.Ready(much), before = { tap("Folder") }) {}

    @Test
    fun foldersSearched() = sheet("new-session-folders-searched", chosen, Loaded.Ready(much), before = { tap("Folder"); search("Search folders", "Order") }) {}

    @Test
    fun foldersNotFound() = sheet("new-session-folders-not-found", chosen, Loaded.Ready(much), before = { tap("Folder"); search("Search folders", "shop") }) {}

    @Test
    fun foldersOpenOnly() =
        sheet("new-session-folders-open-only", chosen, Loaded.Ready(options.copy(folders = options.folders.map { it.copy(open = true) })), before = { tap("Folder") }) {}

    @Test
    fun foldersNotReadAgain() =
        sheet("new-session-folders-not-read-again", chosen, Loaded.Ready(much), unread = "Couldn’t read what a new session can be: the connection was lost.", before = { tap("Folder") }) {}

    @Test
    fun manyModels() = sheet("new-session-many-models", chosen, Loaded.Ready(much), before = { tap("Model") })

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
