package dev.nyx.android.home

import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.home.wide.Chosen
import dev.nyx.android.home.wide.DetailSlots
import dev.nyx.android.home.wide.openPane
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.screens.FOLDABLE
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import java.util.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

/** What is shown beside the tabs, and how a tap changes it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class WideHomeTest {
    @get:Rule
    val compose = createComposeRule()

    private val opened = mutableListOf<Long>()
    private val conversations = mutableListOf<Long>()

    private fun show(workspace: Workspace) = show { workspace }

    private fun show(workspace: () -> Workspace) = compose.setContent {
        NyxTheme(dark = false) {
            WorkspaceScreen(
                macName = "MacBook Pro",
                online = true,
                workspace = workspace(),
                now = NOW,
                bottom = 0.dp,
                actions = HomeActions({ _, _, pane -> opened += pane }, {}, {}, {}, { _, _, pane -> conversations += pane }),
                slots = DetailSlots(
                    single = { Text("single ${it.pane.id}") },
                    inSplit = { Text("split ${it.pane.id}") },
                    below = { Text("keys for ${it.pane.id}") },
                ),
            )
        }
    }

    @Test
    @Config(qualifiers = PHONE)
    fun `every pane of a card is high enough for a finger`() {
        show(SampleWorkspace.waiting(NOW))
        val row = compose.onNode(hasText("dev server") and hasClickAction())
        row.assertHeightIsAtLeast(48.dp)
        row.performClick()
        assertEquals(listOf(12L), opened)
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `a foldable shows one pane, and a tap shows another`() {
        show(SampleWorkspace.waiting(NOW))
        compose.onNodeWithText("single 11").assertExists()
        compose.onNodeWithText("dev server", useUnmergedTree = true).performClick()
        compose.onNodeWithText("single 12").assertExists()
        compose.onNodeWithText("single 11").assertDoesNotExist()
        assertTrue("no other screen is opened", opened.isEmpty())
    }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun `a tablet shows all panes of the tab, and the keys follow the active one`() {
        show(SampleWorkspace.waiting(NOW))
        for (pane in 11..13) compose.onNodeWithText("split $pane").assertExists()
        compose.onNodeWithText("keys for 11").assertExists()
        compose.onNodeWithText("codex", useUnmergedTree = true).performClick()
        for (pane in 21..22) compose.onNodeWithText("split $pane").assertExists()
        compose.onNodeWithText("keys for 21").assertExists()
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `an answer opens the conversation, and the terminal stays beside the tabs`() {
        show(SampleWorkspace.waiting(NOW))
        compose.onNodeWithText("Answer").performClick()
        assertEquals(listOf(11L), conversations)
        compose.onNodeWithText("See terminal").performClick()
        compose.onNodeWithText("single 11").assertExists()
        assertTrue(opened.isEmpty())
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `the pane under the fingers stays when another begins to wait`() {
        val waiting = SampleWorkspace.waiting(NOW)
        val quiet = Workspace(
            waiting.windows.map { window ->
                window.copy(tabs = window.tabs.reversed().map { tab -> tab.copy(panes = tab.panes.map { it.copy(state = Pane.State.Idle, ask = null) }) })
            },
        )
        var now by mutableStateOf(quiet)
        show { now }
        val first = checkNotNull(quiet.openPane(null)).pane.id
        compose.onNodeWithText("single $first").assertExists()
        assertNotEquals(first, waiting.openPane(null)?.pane?.id)
        compose.runOnUiThread { now = waiting }
        compose.onNodeWithText("single $first").assertExists()
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `a pane that was closed leaves its place until another is opened`() {
        val all = SampleWorkspace.waiting(NOW)
        var now by mutableStateOf(all)
        show { now }
        val first = checkNotNull(all.openPane(null)).pane.id
        compose.runOnUiThread {
            now = Workspace(all.windows.map { window -> window.copy(tabs = window.tabs.map { tab -> tab.copy(panes = tab.panes.filter { it.id != first }) }) })
        }
        compose.onNodeWithText("This pane was closed").assertExists()
        compose.onAllNodes(hasText("single", substring = true)).assertCountEquals(0)
    }

    @Test
    fun `without a choice the pane that waits is shown`() {
        val waiting = SampleWorkspace.waiting(NOW)
        assertEquals(11L, waiting.openPane(null)?.pane?.id)
        assertEquals(22L, waiting.openPane(Chosen(tab = 2, pane = 22))?.pane?.id)
        assertEquals("it went to another tab", 2L, waiting.openPane(Chosen(tab = 9, pane = 22))?.tab?.id)
        assertNull("another one would get its keys", waiting.openPane(Chosen(tab = 2, pane = 99)))
        assertNull(Workspace(emptyList()).openPane(null))
    }

    @Test
    fun `the day is the day where the phone is`() {
        val utc = TimeZone.getTimeZone("UTC")
        val midnight = NOW - NOW % 86_400
        assertTrue(sameDay(midnight, midnight + 86_399, utc))
        assertFalse(sameDay(midnight - 1, midnight, utc))
        assertTrue(sameDay(midnight - 1, midnight, TimeZone.getTimeZone("Asia/Tokyo")))
    }
}
