package dev.nyx.android.projects

import android.Manifest
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.Feature
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.FakeTabsLink
import dev.nyx.android.sampleLink
import dev.nyx.android.screens.settle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** The folders with projects, from the settings and from the sheet for a new session, with the sample Mac behind the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class ProjectsFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val mac get() = container.tabs as FakeTabsLink
    private val path get() = compose.onNodeWithContentDescription("Path of a folder on the Mac")

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        pause()
    }

    private fun pause(millis: Long = FakeLink.CHANGE_MS + 200) = compose.settle(millis)

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        pause()
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertIsDisplayed()

    private fun gone(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    /** The clock stands still in these tests, so a scroll is a swipe and a wait. */
    private fun scrollDown() {
        compose.onAllNodes(hasScrollAction()).onFirst().performTouchInput { swipeUp() }
        pause(1_000)
    }

    private fun openSettings() {
        tap("Settings")
        scrollDown()
        tap("Workspaces")
    }

    private fun openFolders() {
        compose.onAllNodesWithText("New session").onFirst().performClick()
        pause()
        tap("Folder")
    }

    private fun add(folder: String) {
        path.performTextReplacement(folder)
        pause(100)
        tap("Add")
    }

    @Test
    fun `one is added in the settings and taken out again, and that of the config file stays`() {
        openSettings()
        sees("~/code")
        sees("3 folders")
        sees("Set in the config file on your Mac")
        compose.onNodeWithText("Add").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Take out ~/code").assertDoesNotExist()
        add(" ~/workspaces/ ")
        sees("40 folders")
        assertEquals("", path.fetchSemanticsNode().config[SemanticsProperties.EditableText].text)
        compose.onNodeWithContentDescription("Take out ~/workspaces").performClick()
        pause()
        gone("40 folders")
        sees("3 folders")
    }

    @Test
    fun `what the Mac says against one is shown, and what was typed stays`() {
        openSettings()
        add("~/nowhere")
        sees("Couldn’t add the folder: there is no such folder on the Mac, and NyX does not make one.")
        path.assertTextContains("~/nowhere")
        compose.activityRule.scenario.recreate()
        pause()
        path.assertTextContains("~/nowhere")
        add("~/Documents")
        gone("Couldn’t add the folder: there is no such folder on the Mac, and NyX does not make one.")
        sees("NyX may not look into this folder: the settings of macOS or of the folder do not let it.")
    }

    @Test
    fun `a list that is not read can be asked for again`() {
        mac.refusal = "NyX is busy"
        openSettings()
        sees("Couldn’t read the workspaces: NyX is busy.")
        tap("Try again")
        sees("~/code")
    }

    @Test
    fun `from the folders of a new session one is added, searched and begun in`() {
        openFolders()
        sees("So far only what is open on your Mac can be chosen.")
        compose.onNodeWithContentDescription("Search folders").assertDoesNotExist()
        tap("Add a folder with projects…")
        sees("Workspaces")
        add("~/workspaces")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        gone("So far only what is open on your Mac can be chosen.")
        compose.onNodeWithContentDescription("Search folders").performTextReplacement("STORE")
        pause(100)
        gone("billing")
        tap("storefront")
        sees("~/workspaces/storefront")
        tap("Start session")
        pause(2_000)
        assertTrue(container.link.workspace.value!!.windows.flatMap { it.tabs }.any { it.folder == "~/workspaces/storefront" })
    }

    /** The list of them was not known before, so nothing tells by itself that it is another one now. */
    @Test
    fun `one that is added after a list that was not read can be begun in`() {
        openFolders()
        mac.refusal = "NyX is busy"
        tap("Add a folder with projects…")
        sees("Couldn’t read the workspaces: NyX is busy.")
        add("~/workspaces")
        sees("40 folders")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        compose.onNodeWithContentDescription("Search folders").performTextReplacement("STORE")
        pause(100)
        sees("storefront")
    }

    @Test
    fun `when the folders are not read again after a change, that is said and can be tried again`() {
        openFolders()
        tap("Add a folder with projects…")
        mac.unread = "NyX is busy"
        add("~/workspaces")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        sees("Couldn’t read the options: NyX is busy.")
        compose.onNodeWithContentDescription("Search folders").assertDoesNotExist()
        mac.unread = null
        tap("Try again")
        gone("Couldn’t read the options: NyX is busy.")
        compose.onNodeWithContentDescription("Search folders").assertIsDisplayed()
    }

    @Test
    fun `what the Mac says against taking one out stands in its row`() {
        openSettings()
        add("~/workspaces")
        mac.refusal = "NyX is busy"
        compose.onNodeWithContentDescription("Take out ~/workspaces").performClick()
        pause()
        val why = compose.onNodeWithText("Couldn’t take the folder out: NyX is busy.").fetchSemanticsNode().boundsInRoot
        assertTrue(why.top > compose.onNodeWithText("40 folders").fetchSemanticsNode().boundsInRoot.top)
    }

    @Test
    fun `without the Mac none can be taken out`() {
        openSettings()
        add("~/workspaces")
        compose.onNodeWithContentDescription("Take out ~/workspaces").assertIsEnabled()
        compose.runOnUiThread { container.sampleLink().show(Scene.Reconnecting) }
        pause()
        compose.onNodeWithContentDescription("Take out ~/workspaces").assertIsNotEnabled()
    }

    @Test
    fun `what the Mac says against one is said also after the page was left`() {
        openSettings()
        path.performTextReplacement("~/workspaces")
        pause(100)
        mac.refusal = "NyX is busy"
        compose.onNodeWithText("Add").performClick()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.mainClock.advanceTimeBy(300)
        pause()
        sees("~/workspaces: Couldn’t add the folder: NyX is busy.")
    }

    @Test
    fun `a search that finds nothing says so, and offers to add one`() {
        openFolders()
        tap("Add a folder with projects…")
        add("~/workspaces")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        compose.onNodeWithContentDescription("Search folders").performTextReplacement("shop")
        pause(100)
        sees("Nothing here has “shop” in it.")
        sees("Add a folder with projects…")
    }

    @Test
    fun `a model is found among many by its id, and stays chosen`() {
        compose.onAllNodesWithText("New session").onFirst().performClick()
        pause()
        tap("Model")
        compose.onNodeWithTag("offers").assertIsDisplayed()
        sees("As set on the Mac")
        compose.onNodeWithContentDescription("Search").performTextReplacement("fable-5")
        pause(100)
        gone("As set on the Mac")
        sees("claude-fable-5-2")
        tap("Fable 5.2")
        sees("Fable 5.2")
        tap("Model")
        compose.onNode(hasText("Fable 5.2")).assertIsDisplayed()
    }

    @Test
    fun `a Mac without them shows nothing of it`() {
        compose.runOnUiThread { container.sampleLink().features.value = Feature.entries.toSet() - Feature.Workspaces }
        pause()
        openFolders()
        compose.onNodeWithTag("offers").assertIsDisplayed()
        gone("Add a folder with projects…")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        pause()
        tap("Settings")
        gone("Workspaces")
    }
}
