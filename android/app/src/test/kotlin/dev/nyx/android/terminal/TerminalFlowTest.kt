package dev.nyx.android.terminal

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key as ComposeKey
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.dp
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.changePane
import dev.nyx.android.sampleLink
import dev.nyx.android.screens.capture
import dev.nyx.android.settings.Key
import dev.nyx.android.settings.PaneSize
import dev.nyx.android.settings.PaneText
import dev.nyx.android.settings.TerminalText
import java.util.concurrent.TimeUnit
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

/** Uses the terminal in the real activity, with the fake Mac behind it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class TerminalFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val app get() = compose.activity.application as NyxApplication
    private val link get() = app.container.sampleLink()
    private val terminal get() = compose.onNode(hasContentDescription("Terminal") and !isSelectable())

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

    /** An agent opens as its conversation. */
    private fun openAgent(pane: String) {
        open(pane)
        compose.onNodeWithContentDescription("Terminal").performClick()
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
    fun `a tap on a picture opens it, and one beside it brings the keyboard`() {
        openAgent("claude")
        settle(1_500)
        // In the frame below "Read 2 images", which is six lines of 19 dp down.
        fun at(x: Int) = with(compose.density) { Offset(x.dp.toPx(), 126.dp.toPx()) }
        terminal.performTouchInput { click(at(80)) }
        settle()
        compose.onNodeWithText("Picture in the terminal").assertExists()
        compose.onNodeWithText("1 of 2").assertExists()
        assertNull(connect())
        key("Close")
        compose.onNodeWithText("Picture in the terminal").assertDoesNotExist()
        terminal.performTouchInput { click(at(330)) }
        settle()
        checkNotNull(connect())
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

    private val inputMethods get() = shadowOf(compose.activity.getSystemService(InputMethodManager::class.java))

    /** What the system says once a keyboard has come up or gone. */
    private fun keyboardIs(shown: Boolean) {
        compose.runOnUiThread {
            val height = if (shown) 500 else 0
            val insets = WindowInsetsCompat.Builder()
                .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, height))
                .setVisible(WindowInsetsCompat.Type.ime(), shown)
                .build()
            ViewCompat.dispatchApplyWindowInsets(compose.activity.window.decorView, insets)
        }
        settle()
    }

    @Test
    fun `the last key brings the keyboard and puts it away`() {
        open("shell")
        assertFalse(inputMethods.isSoftInputVisible)
        key("Show the keyboard")
        assertTrue(inputMethods.isSoftInputVisible)
        keyboardIs(shown = true)
        key("Hide the keyboard")
        assertFalse(inputMethods.isSoftInputVisible)
        keyboardIs(shown = false)
        key("Pipe")
        assertTrue("the keys stay and still type", shown.endsWith("❯ |"))
        assertFalse(inputMethods.isSoftInputVisible)
    }

    @Test
    @Config(qualifiers = "w412dp-h892dp-xhdpi-keysexposed-qwerty")
    fun `an attached keyboard types at once, and after going to another pane`() {
        open("shell")
        terminal.assertIsFocused()
        compose.onRoot().performKeyInput { pressKey(ComposeKey.X) }
        settle()
        assertTrue(shown, shown.endsWith("❯ x"))
        key("All panes")
        tap("Split right")
        settle(2_000)
        terminal.assertIsFocused()
    }

    @Test
    fun `back puts the keyboard away before it leaves the terminal`() {
        open("shell")
        terminal.performClick()
        settle()
        keyboardIs(shown = true)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
        assertFalse(inputMethods.isSoftInputVisible)
        terminal.assertExists()
        keyboardIs(shown = false)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle(1_500)
        terminal.assertDoesNotExist()
    }

    @Test
    fun `the keyboard stays away when the link comes back, with new output and with a scroll`() {
        open("dev server")
        terminal.performClick()
        settle()
        keyboardIs(shown = true)
        key("Hide the keyboard")
        keyboardIs(shown = false)

        compose.runOnUiThread { link.show(Scene.Reconnecting) }
        settle(1_500)
        compose.runOnUiThread { link.show(Scene.NothingWaiting) }
        settle(3_000)
        assertFalse("after the link came back", inputMethods.isSoftInputVisible)
        terminal.performTouchInput { swipeDown() }
        // A tap while the lines still move only stops them.
        repeat(4) { settle() }
        assertFalse("after a scroll", inputMethods.isSoftInputVisible)
        terminal.performClick()
        settle()
        assertTrue("a tap still brings it", inputMethods.isSoftInputVisible)
    }

    /** What the system does to join a keyboard to the view with the focus. */
    private fun connect(info: EditorInfo = EditorInfo()): InputConnection? = compose.runOnUiThread {
        fun View.all(): List<View> =
            listOf(this) + if (this is ViewGroup) (0 until childCount).flatMap { getChildAt(it).all() } else emptyList()
        compose.activity.window.decorView.all().firstNotNullOfOrNull { it.onCreateInputConnection(info) }
    }

    /** In plain text some put a space after each full stop, and "review.sh" becomes "review. sh". */
    @Test
    fun `the keyboard is told that this is no prose`() {
        open("dev server")
        terminal.performClick()
        settle()
        val info = EditorInfo()
        connect(info)
        assertEquals(InputType.TYPE_TEXT_VARIATION_URI, info.inputType and InputType.TYPE_MASK_VARIATION)
        assertTrue(info.inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS != 0)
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
        terminal.performTouchInput { swipeDown() }
        // Until the fling has come to rest.
        repeat(4) { settle() }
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
        openAgent("claude")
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
        assertTrue(app.container.settings.settings.value.terminal.size > TerminalText().size)
        settle(1_500)
        compose.onNodeWithText("columns", substring = true).assertDoesNotExist()
    }

    private val texts get() = app.container.settings.settings.value.paneTexts.values.map { it.mode }

    @Test
    fun `a pane that keeps its size goes between fitting and readable text`() {
        compose.runOnUiThread { app.container.settings.choosePaneSize(PaneSize.KeepMac) }
        open("dev server")
        key("Fit width")
        assertEquals(listOf(PaneText.Mode.Fit), texts)
        terminal.performTouchInput {
            repeat(2) {
                down(0, center - Offset(80f, 0f))
                down(1, center + Offset(80f, 0f))
                advanceEventTime(40)
                up(0)
                up(1)
                advanceEventTime(80)
            }
        }
        settle()
        assertEquals("two fingers tapped twice", listOf(PaneText.Mode.Readable), texts)
        compose.onNodeWithContentDescription("Fit width").assertExists()
    }

    @Test
    fun `a pinch gives such a pane a size of its own`() {
        compose.runOnUiThread { app.container.settings.choosePaneSize(PaneSize.KeepMac) }
        open("dev server")
        terminal.performTouchInput {
            pinch(center - Offset(160f, 0f), center - Offset(60f, 0f), center + Offset(160f, 0f), center + Offset(60f, 0f))
        }
        settle(200)
        assertEquals(listOf(PaneText.Mode.Free), texts)
        assertEquals("the others keep theirs", TerminalText().size, app.container.settings.settings.value.terminal.size)
    }

    @Test
    fun `the keys above the keyboard are those of the settings`() {
        compose.runOnUiThread { app.container.settings.changeKeyRow { it.copy(keys = listOf(Key.Tilde, Key.CtrlC)) } }
        open("dev server")
        compose.onNodeWithContentDescription("Pipe").assertDoesNotExist()
        compose.onNodeWithContentDescription("Control C").assertExists()
        tap("shell")
        settle(1_000)
        key("Tilde")
        assertTrue(shown, shown.endsWith("❯ ~"))
    }

    @Test
    @Config(qualifiers = "w900dp-h900dp-xhdpi")
    fun `beside the tabs of a wide screen the terminal can be typed into`() {
        compose.onAllNodesWithText("shell", useUnmergedTree = true).onFirst().performClick()
        settle(2_000)
        key("Pipe")
        assertTrue(shown, shown.endsWith("❯ |"))
        capture("terminal-beside-the-tabs")
    }

    @Test
    @Config(qualifiers = "w900dp-h900dp-xhdpi")
    fun `the terminal of an agent stands beside its conversation`() {
        compose.onAllNodesWithText("codex", useUnmergedTree = true).onFirst().performClick()
        settle(1_500)
        tap("Conversation")
        settle(2_000)
        terminal.assertExists()
        compose.onNodeWithText("Editing timeout.test.ts…").assertExists()
        capture("terminal-beside-the-conversation")
    }

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-xhdpi")
    fun `on a large tablet the active pane is the live one`() {
        compose.onAllNodesWithText("dev server", useUnmergedTree = true).onFirst().performClick()
        settle(2_000)
        assertTrue(shown, shown.contains("GET "))
        key("Control")
        compose.onNodeWithText("Ctrl is held for the next key. Tap C to stop the server.").assertExists()
        capture("terminal-in-the-split")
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
        compose.onNode(hasText("claude") and isSelectable()).assertIsSelected()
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
    fun `when something else runs after the yes the pane stays, and it is asked again`() {
        open("dev server")
        key("More")
        tap("Close")
        settle(1_000)
        compose.runOnUiThread { link.change { all -> all.changePane(12) { it.copy(detail = "vim") } } }
        tap("Close pane")
        settle(2_000)
        compose.onNodeWithText("What runs in the pane has changed, so it was not closed.").assertExists()
        compose.onNodeWithText("vim is still running. Closing the pane stops it.").assertExists()
        tap("Close pane")
        settle(2_000)
        compose.onNodeWithText("dev server").assertDoesNotExist()
    }

    @Test
    fun `a split leads to the new pane`() {
        openAgent("claude")
        key("All panes")
        tap("Split right")
        settle(2_000)
        compose.onNode(hasText("claude") and isSelectable()).assertExists()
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
