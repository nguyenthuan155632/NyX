package dev.nyx.android.screens

import android.content.Context
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Dp
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.NotAnswering
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.FakePictures
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.fake.changePane
import dev.nyx.android.look.LookEntry
import dev.nyx.android.look.shot
import dev.nyx.android.main.Destination
import dev.nyx.android.main.KeptPane
import dev.nyx.android.main.MainFrame
import dev.nyx.android.words.waitingPanes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class HomeScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val waiting = SampleWorkspace.waiting(NOW)
    private val quiet = SampleWorkspace.quiet(NOW)

    private fun show(fontScale: Float = 1f, status: Int = 36, content: @Composable () -> Unit) =
        compose.show(dark = theme == "dark", fontScale, status, content = content)

    private fun home(name: String, workspace: Workspace?, online: Boolean = true, fontScale: Float = 1f) {
        show(fontScale) { Home(workspace, online) }
        capture("$name-$theme")
    }

    private fun page(name: String, destination: Destination?, content: @Composable (Dp) -> Unit) {
        show { MainFrame(destination, 0, {}) { content(it) } }
        capture("$name-$theme")
    }

    @Test
    fun anAgentIsWaiting() = home("home-an-agent-is-waiting", waiting)

    @Test
    fun theMacDoesNotAnswer() {
        show { Home(waiting, online = true, notice = { NotAnswering() }) }
        capture("home-not-answering-$theme")
    }

    @Test
    fun anAgentIsKeptOnTheMac() = home("home-an-agent-is-kept", SampleWorkspace.kept(NOW))

    @Test
    fun aDialogIsOpen() = home("home-a-dialog-is-open", SampleWorkspace.dialog(NOW))

    @Test
    fun aPaneIsKeptOnTheMac() = page("pane-kept", null) { bottom ->
        KeptPane(SampleWorkspace.kept(NOW).waitingPanes().first().pane, bottom) {}
    }

    @Test
    fun toApproveHere() = home(
        "home-to-approve-here",
        waiting.asking(AgentAsk.Permission("a", "Run the database migration on staging?", "Bash", "pnpm db:migrate --env staging")),
    )

    @Test
    fun toChooseHere() = home(
        "home-to-choose-here",
        waiting.asking(
            AgentAsk.Choice(
                "a",
                "What should happen to an expired session?",
                listOf("Log out at once", "Warn first", "Extend the session").map { AgentAsk.Option(it) },
            ),
        ),
    )

    private fun Workspace.asking(ask: AgentAsk) = changePane(waitingPanes().first().pane.id) {
        it.copy(question = ask.question, ask = ask)
    }

    /** With what the Mac sent last. */
    private val entry = LookEntry(
        {}, {},
        PhoneNote(1, "Checkout, narrow", pane = 21, at = NOW - 240, picture = PhoneNote.Size(1600, 1000)),
        PictureStore(Dispatchers.Unconfined) { note, _, side ->
            Loaded.Ready(FakePictures.read(PictureRef(note, width = 1600, height = 1000), side))
        },
    )

    private fun withPictures(name: String, workspace: Workspace, status: Int = 36) {
        runBlocking { entry.pictures.load(checkNotNull(entry.newest?.shot), 512) }
        show(status = status) { Home(workspace, online = true, look = entry) }
        capture("$name-$theme")
    }

    @Test
    fun picturesOfTheMac() = withPictures("home-pictures-of-the-mac", quiet)

    @Test
    fun picturesOfTheMacWhileWaiting() = withPictures("home-pictures-of-the-mac-waiting", waiting)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun picturesOfTheMacInLandscape() = withPictures("landscape-home-pictures-of-the-mac", quiet, status = 0)

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun picturesOfTheMacOnATablet() = withPictures("tablet-pictures-of-the-mac", quiet, status = 28)

    @Test
    fun nothingWaiting() = home("home-nothing-waiting", quiet)

    @Test
    fun disconnected() {
        // As in the design: 14:32 needs a clock of 24 hours.
        val context = ApplicationProvider.getApplicationContext<Context>()
        Settings.System.putString(context.contentResolver, Settings.System.TIME_12_24, "24")
        show { Home(quiet, online = false) }
        capture("home-disconnected-last-known-state-$theme")
    }

    @Test
    fun disconnectedWhileWaiting() = home("home-disconnected-while-waiting", waiting, online = false)

    @Test
    fun noTabs() = home("home-empty-no-tabs-open", Workspace(emptyList()))

    @Test
    fun versions() {
        show { Home(null, online = false, mismatch = LinkState.VersionMismatch("MacBook Pro", "2.2", "2.4")) }
        capture("home-error-versions-don-t-match-$theme")
    }

    @Test
    fun howToUpdate() {
        show { Home(null, online = false, mismatch = LinkState.VersionMismatch("MacBook Pro", "2.2", "2.4")) }
        compose.openSheet("Show me how")
        compose.onNodeWithText("Done").assertExists()
        capture("home-how-to-update-$theme")
    }

    @Test
    fun theMacWasNotReached() {
        home("home-not-reached", null, online = false)
        compose.onNodeWithText("Can’t reach your Mac").assertExists()
        compose.onNodeWithText("Try again").assertExists()
        compose.onNodeWithText("This is how it was", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Getting your tabs").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun theMacWasNotReachedInLandscape() = home("landscape-home-not-reached", null, online = false)

    /** Nobody knows yet whether the Mac is there, so nothing says that it is away. */
    @Test
    fun theFirstTryIsUnderWay() {
        show { Home(null, online = false, connecting = true) }
        capture("home-connecting-$theme")
        compose.onNodeWithText("Mac offline", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Can’t reach your Mac").assertDoesNotExist()
        compose.onNodeWithText("Getting your tabs").assertExists()
    }

    @Test
    fun beforeTheFirstSnapshot() = home("home-loading-reading-the-tabs", null)

    @Test
    fun largeFont() = home("home-large-font", waiting, fontScale = 2f)

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = home("home-an-agent-is-waiting-tablet", waiting)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = wide("landscape-home", status = 0)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscapeOffline() = wide("landscape-home-offline", status = 0, online = false)

    @Test
    @Config(qualifiers = FOLDABLE)
    fun foldable() = wide("foldable-tabs-and-terminal")

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun largeTablet() = wide("tablet-workspace-with-the-real-split")

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun largeTabletOffline() = wide("tablet-workspace-offline", online = false)

    private fun wide(name: String, status: Int = 28, online: Boolean = true) {
        show(status = status) { Home(waiting, online) }
        capture("$name-$theme")
    }

    /** The clock runs by itself here: a sheet needs its window laid out before it slides in. */
    private fun ComposeContentTestRule.openSheet(button: String) {
        mainClock.autoAdvance = true
        onNodeWithText(button).performClick()
        waitForIdle()
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

@Composable
internal fun Home(workspace: Workspace?, online: Boolean, mismatch: LinkState.VersionMismatch? = null, look: LookEntry? = null, connecting: Boolean = false, notice: (@Composable () -> Unit)? = null) {
    MainFrame(Destination.Workspace, workspace?.waitingPanes().orEmpty().size, {}, notice = notice) { bottom ->
        WorkspaceScreen(
            macName = "MacBook Pro",
            online = online,
            workspace = workspace,
            now = NOW,
            bottom = bottom,
            actions = HomeActions({ _, _, _ -> }, {}, {}, {}, { _, _, _ -> }, split = {}, answers = { NoAnswers }, openUsage = {}),
            lastSeen = NOW - 60,
            mismatch = mismatch,
            look = look,
            connecting = connecting,
        )
    }
}

private object NoAnswers : AskAnswers {
    override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
}
