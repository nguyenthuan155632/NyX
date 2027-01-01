package dev.nyx.android

import android.Manifest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import dev.nyx.android.link.Feature
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.FakeTabsLink
import dev.nyx.android.link.fake.changePane
import dev.nyx.android.link.fake.changeTab
import dev.nyx.android.screens.settle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** A new session with everything that can be chosen, and the menu of a tab, with the sample Mac behind the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class TabsFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val mac get() = container.tabs as FakeTabsLink
    private val titles get() = container.link.workspace.value!!.windows.flatMap { it.tabs }.map { it.title }

    @Before
    fun openTheTabs() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        settle()
    }

    private fun settle(millis: Long = 500) = compose.settle(millis)

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        settle()
    }

    private fun sees(text: String) = compose.onNodeWithText(text, substring = true).assertIsDisplayed()

    private fun gone(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    /** Only the folders of open tabs can be chosen then. */
    private fun withoutProjects() {
        container.sampleLink().features.value = Feature.entries.toSet() - Feature.Workspaces
        settle()
    }

    private fun openSheet() {
        compose.onAllNodesWithText("New session").onFirst().performScrollTo().performClick()
        settle(FakeLink.CHANGE_MS + 500)
    }

    private fun menu(tab: String) {
        compose.onNodeWithContentDescription("More for $tab").performClick()
        settle()
    }

    @Test
    fun `an agent is started with what was chosen, and its first prompt stands there until it has it`() {
        openSheet()
        tap("Claude Code")
        tap("Model")
        tap("Sonnet 5.6")
        tap("Effort")
        tap("high")
        compose.onNodeWithContentDescription("Describe a task").performTextInput("Find the slow query")
        settle()
        tap("Start session")
        settle(FakeAgentLink.START_MS + 500)
        val order = mac.started.single()
        assertEquals(listOf("claude", "claude-sonnet-5-6", "high", null, "Find the slow query"), listOf(order.program, order.model, order.effort, order.mode, order.prompt))
        sees("Ask claude")
        sees("Find the slow query")
        sees("Goes to the agent once it is ready")
        settle(FakeAgentLink.FIRST_MS + FakeAgentSession.READ_MS)
        sees("Find the slow query")
        gone("Goes to the agent once it is ready")

        // The same again is one tap away, without the prompt.
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
        openSheet()
        sees("Sonnet 5.6")
        gone("Find the slow query")
    }

    @Test
    fun `a shell is asked for nothing more, and leads to its terminal`() {
        openSheet()
        tap("Shell")
        gone("Model")
        compose.onNodeWithContentDescription("Describe a task").assertDoesNotExist()
        tap("Open a shell")
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals(TabOrder(mac.started.single().window, mac.started.single().folder, "shell"), mac.started.single())
        gone("Open a shell")
        gone("Window 1")
    }

    @Test
    fun `what the Mac says against it stands in the sheet`() {
        openSheet()
        mac.refusal = "no room for another tab"
        tap("Start session")
        settle(FakeLink.CHANGE_MS + 500)
        sees("Couldn’t start a new session: no room for another tab.")
        tap("Start session")
        settle(FakeAgentLink.START_MS + 500)
        gone("Start session")
        assertEquals(1, mac.started.size)
    }

    @Test
    fun `a Mac that cannot do more opens a tab, and its tabs have no menu`() {
        compose.runOnUiThread { container.sampleLink().features.value = Feature.entries.toSet() - Feature.NewTabs - Feature.TabMenu }
        settle()
        val before = titles.size
        compose.onNodeWithContentDescription("More for ${titles.first()}").assertDoesNotExist()
        gone("New session")
        compose.onAllNodesWithText("New tab").onFirst().performScrollTo().performClick()
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals(before + 1, titles.size)
    }

    @Test
    fun `a tab gets a name, and gives it back`() {
        val first = titles.first()
        menu(first)
        gone("Reset name")
        tap("Rename")
        compose.onNodeWithContentDescription("Name of the tab").performTextReplacement("Payments")
        settle()
        tap("Save")
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals("Payments", titles.first())
        gone("Save")
        menu("Payments")
        tap("Reset name")
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals(first, titles.first())
    }

    @Test
    fun `a tab in which something runs is closed after a question`() {
        val busy = container.link.workspace.value!!.windows.flatMap { it.tabs }.first { tab -> tab.panes.any { it.state.name in setOf("Working", "Running") } }.title
        val before = titles.size
        menu(busy)
        tap("Close tab")
        settle(FakeLink.CHANGE_MS + 500)
        sees("Closing the tab stops it")
        tap("Keep it")
        assertEquals(before, titles.size)
        menu(busy)
        tap("Close tab")
        settle(FakeLink.CHANGE_MS + 500)
        tap("Close tab")
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals(before - 1, titles.size)
    }

    @Test
    fun `a tab that may not be closed says why`() {
        mac.refusal = "this is the last tab"
        menu(titles.first())
        tap("Close tab")
        settle(FakeLink.CHANGE_MS + 200)
        compose.onNode(hasText("Couldn’t close the tab: this is the last tab.")).assertIsDisplayed()
    }

    @Test
    fun `a new session from a tab is in its folder`() {
        val tab = container.link.workspace.value!!.windows.first().tabs[1]
        menu(tab.title)
        // The one of the menu: the window has a button of the same name behind it.
        compose.onAllNodesWithText("New session").onLast().performClick()
        settle()
        settle(FakeLink.CHANGE_MS + 500)
        tap("Start session")
        settle(FakeAgentLink.START_MS + 500)
        val started = container.link.workspace.value!!.windows.first().tabs.last()
        assertEquals(tab.folder, started.folder)
    }

    private fun change(edit: (Workspace) -> Workspace) {
        compose.runOnUiThread { container.sampleLink().change(edit) }
        settle()
    }

    private fun putAway() {
        compose.onNodeWithContentDescription("Close this sheet").performSemanticsAction(SemanticsActions.OnClick)
        settle(100)
    }

    private fun turn() {
        compose.activityRule.scenario.recreate()
        settle(100)
    }

    private fun write(field: String, text: String) {
        compose.onNodeWithContentDescription(field).performTextReplacement(text)
        settle(100)
    }

    @Test
    @Config(qualifiers = "w700dp-h1000dp-xhdpi")
    fun `an open menu goes with its tab, and not to the one that takes its place`() {
        menu("web")
        sees("Close tab")
        val next = Tab(90, "docs", "~/docs", null, Layout.Leaf(91), listOf(Pane(91, "shell", Pane.Kind.Shell, Pane.State.Idle)))
        change { now -> now.copy(windows = now.windows.map { if (it.id == 1L) it.copy(tabs = listOf(it.tabs.first(), next)) else it }) }
        compose.onNodeWithContentDescription("More for docs").assertExists()
        gone("Close tab")
    }

    @Test
    fun `a refusal after the sheet was put away is said, and the next sheet has the prompt`() {
        openSheet()
        write("Describe a task", "Find the slow query")
        mac.refusal = "no room for another tab"
        tapQuickly("Start session")
        putAway()
        settle(FakeLink.CHANGE_MS)
        sees("no room for another tab")
        gone("Start session")
        openSheet()
        compose.onNodeWithContentDescription("Describe a task").assertTextContains("Find the slow query")
        putAway()
        openSheet()
        gone("Find the slow query")
    }

    /** Before the Mac has answered. */
    private fun tapQuickly(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.mainClock.advanceTimeBy(50)
    }

    @Test
    fun `a refusal after the pairing was given up is said, and the prompt is kept`() {
        openSheet()
        write("Describe a task", "Find the slow query")
        mac.refusal = "no room for another tab"
        tapQuickly("Start session")
        compose.runOnUiThread { container.link.unpair() }
        // The page fades away before the Mac answers.
        settle(100)
        settle(FakeLink.CHANGE_MS)
        sees("Couldn’t start a new session")
        assertEquals("Find the slow query", container.newSessions.unsent.value)
    }

    @Test
    fun `a first prompt that the agent would run is refused in the sheet, which keeps it`() {
        openSheet()
        write("Describe a task", "!rm -rf build")
        tap("Start session")
        settle(FakeLink.CHANGE_MS + 500)
        sees("the agent would run what begins with ! in a shell")
        compose.onNodeWithContentDescription("Describe a task").assertTextContains("!rm -rf build")
        assertEquals(emptyList<TabOrder>(), mac.started)
    }

    @Test
    fun `when something else runs after the yes the tab stays, and the new list is asked about`() {
        menu("api-server")
        tap("Close tab")
        settle(FakeLink.CHANGE_MS)
        change { now -> now.changePane(12) { it.copy(detail = "vim") } }
        tap("Close tab")
        settle(FakeLink.CHANGE_MS)
        sees("What runs in the tab has changed")
        assertEquals("api-server", titles.first())
        tap("Close tab")
        settle(FakeLink.CHANGE_MS)
        assertEquals(listOf("web", "infra"), titles)
    }

    @Test
    fun `a folder that is gone is not replaced by another`() {
        withoutProjects()
        openSheet()
        change { it.changeTab(1) { null } }
        tap("Start session")
        settle(FakeLink.CHANGE_MS + 500)
        assertEquals(emptyList<TabOrder>(), mac.started)
        sees("Choose a folder")
        compose.onNodeWithText("Start session").assertIsNotEnabled()
        tap("Folder")
        compose.onAllNodesWithText("infra").onLast().performClick()
        settle()
        tap("Start session")
        settle(FakeAgentLink.START_MS + 500)
        assertEquals("~/code/infra", container.link.workspace.value!!.windows.first().tabs.last().folder)
    }

    @Test
    fun `a name that was not touched is not sent, also when the tab has another one by now`() {
        menu("web")
        tap("Rename")
        change { now -> now.changeTab(2) { it.copy(title = "vitest") } }
        tap("Save")
        settle(FakeLink.CHANGE_MS + 500)
        val tab = container.link.workspace.value!!.windows.first().tabs[1]
        assertEquals("vitest", tab.title)
        assertFalse(tab.named)
        gone("Save")
    }

    @Test
    fun `the answer to one name leaves the sheet of the next tab alone`() {
        for (refusal in listOf(null, "it is busy")) {
            menu("api-server")
            tap("Rename")
            write("Name of the tab", "servers")
            mac.refusal = refusal
            tapQuickly("Save")
            compose.onNodeWithContentDescription("Close this sheet").performSemanticsAction(SemanticsActions.OnClick)
            compose.mainClock.advanceTimeBy(600)
            compose.onNodeWithContentDescription("More for web").performClick()
            compose.mainClock.advanceTimeBy(400)
            tapQuickly("Rename")
            assertEquals("the Mac has not answered yet", "api-server", titles.first())
            settle(FakeLink.CHANGE_MS)
            compose.onNodeWithContentDescription("Name of the tab").assertTextContains("web")
            // Over the page, which is behind the sheet.
            if (refusal != null) compose.onNodeWithText(refusal, substring = true).assertExists()
            putAway()
            change { now -> now.changeTab(1) { it.copy(title = "api-server") } }
        }
    }

    @Test
    fun `turning the phone keeps the question whether to close, and brings what the Mac says`() {
        menu("api-server")
        tap("Close tab")
        settle(FakeLink.CHANGE_MS)
        sees("Closing the tab stops it")
        turn()
        sees("Closing the tab stops it")
        mac.refusal = "not now"
        tapQuickly("Close tab")
        turn()
        settle(FakeLink.CHANGE_MS)
        sees("not now")
        tapQuickly("Close tab")
        turn()
        settle(FakeLink.CHANGE_MS)
        gone("Close tab")
        assertEquals(listOf("web", "infra"), titles)
    }

    @Test
    fun `with only editors open a session can be started in their window`() {
        withoutProjects()
        change { now ->
            val first = now.windows.first()
            val editor = first.tabs.first().let { it.copy(layout = Layout.Leaf(12), panes = listOf(Pane(12, "a.rs", Pane.Kind.Editor, Pane.State.Idle))) }
            now.copy(windows = listOf(first.copy(tabs = listOf(editor))))
        }
        sees("Only editors are open")
        gone("No tabs open")
        tap("New session")
        settle(FakeLink.CHANGE_MS)
        sees("No folder is open on your Mac")
    }

    @Test
    fun `a window with only editors says so beside the others`() {
        // The list is short enough then to show both windows.
        change { now -> now.changeTab(2) { null }.changePane(31) { it.copy(kind = Pane.Kind.Editor) } }
        compose.onNodeWithText("Only editors").assertExists()
        gone("0 tabs")
    }
}
