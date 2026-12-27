package dev.nyx.android.terminal

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.dp
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** Uses the terminal in the real activity, with the fake Mac behind it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class TerminalFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = compose.activity.application as NyxApplication
    private val link get() = app.container.link as FakeLink
    private val terminal get() = compose.onNodeWithContentDescription("Terminal")

    private val shown: String
        get() = terminal.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString("\n") { it.text }

    @Before
    fun holdTheClock() {
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { link.show(Scene.NothingWaiting) }
        settle()
    }

    private fun settle(millis: Long = 600) {
        repeat(4) {
            ShadowLooper.idleMainLooper(millis / 4, TimeUnit.MILLISECONDS)
            compose.mainClock.advanceTimeBy(300)
        }
        ShadowLooper.idleMainLooper(50, TimeUnit.MILLISECONDS)
        compose.mainClock.advanceTimeByFrame()
    }

    private fun open(pane: String) {
        compose.onNodeWithText(pane, useUnmergedTree = true).performClick()
        settle(1_500)
    }

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        settle()
    }

    private fun key(spoken: String) {
        compose.onNodeWithContentDescription(spoken).performClick()
        settle()
    }

    @Test
    fun `the extra keys type into the shell`() {
        open("dev server")
        tap("shell")
        settle(1_000)
        assertTrue(shown, shown.trimEnd().endsWith("❯"))
        key("Pipe")
        key("Tilde")
        assertTrue(shown, shown.endsWith("❯ |~"))
    }

    @Test
    fun `a tap brings the keyboard, which types into the pane`() {
        open("dev server")
        tap("shell")
        settle(1_000)
        assertNull("no keyboard before the tap", connect())
        terminal.performClick()
        settle()
        val keyboard = checkNotNull(connect())
        compose.runOnUiThread {
            keyboard.setComposingText("vie", 1)
            keyboard.setComposingText("viê", 1)
            keyboard.commitText("việt", 1)
        }
        settle()
        assertTrue(shown, shown.endsWith("❯ việt"))
    }

    /** What the system does to join a keyboard to the view with the focus. */
    private fun connect(): InputConnection? = compose.runOnUiThread {
        fun View.all(): List<View> =
            listOf(this) + if (this is ViewGroup) (0 until childCount).flatMap { getChildAt(it).all() } else emptyList()
        compose.activity.window.decorView.all().firstNotNullOfOrNull { it.onCreateInputConnection(EditorInfo()) }
    }

    @Test
    fun `ctrl is held for one key`() {
        open("dev server")
        key("Control")
        compose.onNodeWithText("Ctrl is held for the next key. Tap C to stop the server.").assertExists()
        key("Slash")
        compose.onNodeWithText("Ctrl is held for the next key. Tap C to stop the server.").assertDoesNotExist()
    }

    @Test
    fun `scrolling up shows the history and stays there while the server prints`() {
        open("dev server")
        repeat(4) {
            terminal.performTouchInput { swipeDown() }
            settle()
        }
        settle(1_000)
        val before = shown
        assertTrue(before, before.lines().count { it.contains("GET  /items/") } > 10)
        assertFalse(before, before.contains("/auth/refresh"))
        settle(3_000)
        assertEquals(before, shown)

        compose.onNodeWithContentDescription("Jump to the bottom").performClick()
        settle()
        compose.onNodeWithContentDescription("Jump to the bottom").assertDoesNotExist()
        val bottom = shown
        settle(3_000)
        assertTrue("new output shows at the bottom", bottom != shown)
    }

    @Test
    fun `a swipe goes to the next pane`() {
        open("claude")
        terminal.performTouchInput { swipeLeft() }
        settle(1_500)
        compose.onNodeWithText("dev server").assertIsSelected()
    }

    @Test
    fun `a pinch changes the text size and is remembered`() {
        open("dev server")
        terminal.performTouchInput {
            pinch(center - Offset(60f, 0f), center - Offset(160f, 0f), center + Offset(60f, 0f), center + Offset(160f, 0f))
        }
        settle(200)
        assertTrue(app.container.terminalSettings.settings.value.textSize > TextSizes.DEFAULT)
        settle(1_500)
        compose.onNodeWithText("columns", substring = true).assertDoesNotExist()
    }

    @Test
    fun `a long press selects a word, and copy takes it`() {
        open("dev server")
        tap("shell")
        settle(1_000)
        // The second word of the second line: "pnpm".
        terminal.performTouchInput { longClick(Offset((14 + 4 * 7.5f).dp.toPx(), (12 + 1.5f * 19).dp.toPx())) }
        settle()
        tap("Copy")
        val clipboard = compose.activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        assertEquals("pnpm", clipboard.primaryClip?.getItemAt(0)?.text.toString())
        compose.onNodeWithText("Copy").assertDoesNotExist()
        key("Paste")
        assertTrue(shown, shown.endsWith("❯ pnpm"))
    }

    @Test
    fun `the handles move the ends of the selection`() {
        open("dev server")
        tap("shell")
        settle(1_000)
        terminal.performTouchInput { longClick(Offset((14 + 4 * 7.5f).dp.toPx(), (12 + 1.5f * 19).dp.toPx())) }
        settle()
        // Five cells to the right, in small steps as a finger does it.
        compose.onNodeWithContentDescription("End of the selection").performTouchInput {
            swipe(center, center + Offset((5 * 7.5f).dp.toPx(), 0f), durationMillis = 400)
        }
        settle()
        // And one line up, two cells to the left.
        compose.onNodeWithContentDescription("Start of the selection").performTouchInput {
            swipe(center, center - Offset((2 * 7.5f).dp.toPx(), 19.dp.toPx()), durationMillis = 400)
        }
        settle()
        tap("Copy")
        val clipboard = compose.activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        assertEquals("~/code/api-server on fix/login-timeout\n❯ pnpm test", clipboard.primaryClip?.getItemAt(0)?.text.toString())
    }

    @Test
    fun `the microphone is asked for when the voice key is first used`() {
        open("dev server")
        key("Speak")
        settle(1_000)
        val asked = shadowOf(compose.activity).lastRequestedPermission
        assertEquals(listOf(Manifest.permission.RECORD_AUDIO), asked?.requestedPermissions?.toList())
    }

    @Test
    fun `a selection goes to the agent of the tab, not sent`() {
        open("dev server")
        tap("shell")
        settle(1_000)
        terminal.performTouchInput { longClick(Offset((14 + 4 * 7.5f).dp.toPx(), (12 + 1.5f * 19).dp.toPx())) }
        settle()
        tap("Send to agent")
        settle(1_500)
        compose.onNodeWithText("claude").assertIsSelected()
        assertTrue(shown, shown.endsWith("pnpm"))
    }

    @Test
    fun `closing a running pane asks first`() {
        open("dev server")
        key("More")
        tap("Close")
        settle(1_000)
        compose.onNodeWithText("Close dev server?").assertExists()
        tap("Keep it")
        compose.onNodeWithText("dev server").assertIsSelected()

        key("More")
        tap("Close")
        settle(1_000)
        tap("Close pane")
        settle(2_000)
        compose.onNodeWithText("dev server").assertDoesNotExist()
        compose.onNodeWithText("shell").assertIsSelected()
    }

    @Test
    fun `a split leads to the new pane`() {
        open("claude")
        key("More")
        tap("Split right")
        settle(2_000)
        compose.onNodeWithText("claude").assertExists()
        assertTrue(shown, shown.trim() == "❯")
        assertEquals(4, link.workspace.value!!.windows.first().tabs.first().panes.size)
    }

    @Test
    fun `without the link the pane can be read but not typed into`() {
        open("dev server")
        compose.onNodeWithContentDescription("Pipe").assertIsEnabled()
        compose.runOnUiThread { link.show(Scene.Reconnecting) }
        settle()
        compose.onNodeWithText("Mac offline.", substring = true).assertExists()
        compose.onNodeWithContentDescription("Pipe").assertIsNotEnabled()
        tap("Retry")
        settle(FakeLink.RECONNECT_MS)
        compose.onNodeWithText("Mac offline.", substring = true).assertDoesNotExist()
        compose.onNodeWithContentDescription("Pipe").assertIsEnabled()
    }

    @Test
    fun `a pane closed on the Mac says so and leads elsewhere`() {
        open("dev server")
        compose.runOnUiThread {
            link.change { all ->
                all.copy(windows = all.windows.map { window ->
                    window.copy(tabs = window.tabs.map { tab -> tab.copy(panes = tab.panes.filter { it.id != 12L }) })
                })
            }
        }
        settle()
        compose.onNodeWithText("This pane is gone").assertExists()
        tap("Go to another pane")
        settle(1_000)
        terminal.assertExists()
    }
}
