package dev.nyx.android

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** Walks through the real activity with the fake Mac behind it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class AppFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val link get() = (compose.activity.application as NyxApplication).container.link as FakeLink
    private val code get() = compose.onNodeWithContentDescription("Pairing code, six characters")

    // The animated dots never come to rest, so the clock only moves when told to.
    @Before
    fun holdTheClock() {
        compose.mainClock.autoAdvance = false
        settle()
    }

    private fun settle(millis: Long = 500) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(3) {
            compose.mainClock.advanceTimeBy(400)
            ShadowLooper.idleMainLooper(50, TimeUnit.MILLISECONDS)
        }
    }

    private fun show(scene: Scene) {
        compose.runOnUiThread { link.show(scene) }
        settle()
    }

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        settle()
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertExists()

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
    }

    @Test
    fun `pairing by code leads to the workspace`() {
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        code.performTextInput("k7m")
        settle()
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        code.performTextInput("4pq")
        settle()
        compose.onNodeWithText("Pair").assertIsEnabled()

        compose.onNodeWithText("Pair").performClick()
        settle(100)
        sees("Looking for your Mac")
        settle(FakeLink.SEARCH_MS)
        sees("Paired with MacBook Pro")
        tap("Show my tabs")
        settle(FakeLink.SNAPSHOT_MS)
        sees("One agent is waiting")
    }

    @Test
    fun `an unreachable Mac can be given by its address`() {
        code.performTextInput(FakeLink.NO_ANSWER_CODE)
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("Can’t reach your Mac")

        tap("Enter the Mac’s address")
        compose.onNodeWithContentDescription("Tailscale name or IP address of the Mac").performTextReplacement("mac")
        code.performTextInput("K7M4PQ")
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("Paired with MacBook Pro")
    }

    @Test
    fun `back leads out of every pairing screen`() {
        for (scene in listOf(Scene.Searching, Scene.NotAnswering, Scene.WrongCode, Scene.CodeExpired, Scene.Paired)) {
            show(scene)
            back()
            sees("Your Mac’s terminal, in your hand")
        }
    }

    @Test
    fun `a wrong code is typed again`() {
        show(Scene.WrongCode)
        sees("That code didn’t match")
        tap("Try again")
        sees("Your Mac’s terminal, in your hand")
    }

    @Test
    fun `scanning asks for the camera, and typing is one tap away`() {
        tap("Scan the code instead")
        sees("Point at the code")
        tap("Type the code instead")
        sees("Your Mac’s terminal, in your hand")
    }

    @Test
    fun `Tailscale opens in the store when it is not installed`() {
        show(Scene.NotAnswering)
        tap("Open Tailscale")
        val intent = shadowOf(compose.activity).nextStartedActivity
        assertEquals("market://details?id=com.tailscale.ipn", intent?.dataString)
    }

    @Test
    fun `an answer quiets the workspace`() {
        show(Scene.AgentWaiting)
        tap("Answer")
        settle()
        settle(FakeAgentSession.READ_MS)
        sees("claude wants to run a command")
        tap("Approve once")
        settle(FakeLink.CHANGE_MS)
        back()
        sees("All quiet")
    }

    @Test
    fun `an agent opens as a conversation, with its terminal one tap away`() {
        show(Scene.NothingWaiting)
        compose.onNodeWithText("codex", useUnmergedTree = true).performClick()
        settle()
        settle(FakeAgentSession.READ_MS)
        sees("Working in web")
        sees("Editing timeout.test.ts")
        compose.onNodeWithContentDescription("Terminal").performClick()
        settle()
        sees("The terminal arrives in the next version.")
        back()
        sees("Working in web")
        show(Scene.Reconnecting)
        sees("Last seen working")
        tap("Retry")
        settle(FakeLink.RECONNECT_MS)
        sees("Working in web")
        back()
        sees("All quiet")
    }

    @Test
    fun `turning the phone keeps the conversation and the draft`() {
        show(Scene.NothingWaiting)
        compose.onNodeWithText("claude", useUnmergedTree = true).performClick()
        settle()
        settle(FakeAgentSession.READ_MS)
        compose.onNodeWithContentDescription("Reply").performTextInput("Try again")
        settle()
        compose.activityRule.scenario.recreate()
        settle()
        sees("Editing timeout.test.ts")
        sees("Try again")
    }

    @Test
    fun `a pane leads to its terminal, and back`() {
        show(Scene.AgentWaiting)
        compose.onNodeWithText("dev server", useUnmergedTree = true).performClick()
        settle()
        sees("The terminal arrives in the next version.")
        sees("dev server")
        back()
        sees("One agent is waiting")
        tap("See terminal")
        sees("claude")
    }

    @Test
    fun `a new tab shows up in its window`() {
        show(Scene.NothingWaiting)
        compose.onAllNodesWithText("New tab").onFirst().performClick()
        settle(FakeLink.CHANGE_MS)
        sees("3 tabs")
    }

    @Test
    fun `a dropped link keeps the workspace and comes back`() {
        show(Scene.AgentWaiting)
        show(Scene.Reconnecting)
        sees("Reconnecting to MacBook Pro…")
        sees("One agent is waiting")
        compose.onNodeWithText("Answer").assertIsNotEnabled()
        tap("Try now")
        settle(FakeLink.RECONNECT_MS)
        compose.onNodeWithText("Reconnecting to MacBook Pro…").assertDoesNotExist()
        compose.onNodeWithText("Answer").assertIsEnabled()
    }

    @Test
    fun `the settings unpair the Mac after a question`() {
        show(Scene.NothingWaiting)
        tap("Settings")
        compose.onNodeWithText("System").assertIsSelected()
        tap("Dark")
        compose.onNodeWithText("Dark").assertIsSelected()
        tap("Unpair")
        sees("Unpair MacBook Pro?")
        tap("Keep it")
        sees("Paired Mac")
    }

    @Test
    fun `the destinations not built yet say so`() {
        show(Scene.NothingWaiting)
        tap("Changes")
        compose.onNode(hasText("comes with a later version", substring = true)).assertExists()
        tap("Findings")
        compose.onNode(hasText("come with a later version", substring = true)).assertExists()
        back()
        sees("All quiet")
    }
}
