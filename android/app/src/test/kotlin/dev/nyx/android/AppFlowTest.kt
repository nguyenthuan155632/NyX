package dev.nyx.android

import android.Manifest
import android.app.NotificationManager
import android.provider.Settings
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import dev.nyx.android.link.Feature
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper

/** Walks through the real activity with the fake Mac behind it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class AppFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val link get() = (compose.activity.application as NyxApplication).container.sampleLink()
    private val code get() = compose.onNodeWithContentDescription("Pairing code, six characters")

    private val address get() = compose.onNodeWithContentDescription("Your Mac’s Tailscale name")

    // The animated dots never come to rest, so the clock only moves when told to.
    @Before
    fun holdTheClock() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        shadowOf(compose.activity.getSystemService(NotificationManager::class.java)).setNotificationsEnabled(true)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { link.show(Scene.EnterCode) }
        settle()
    }

    private fun settle(millis: Long = 500) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(3) {
            // What a link changed: Compose hands that on by itself only in the first test of the process.
            Snapshot.sendApplyNotifications()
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

    /** For how long is said too. */
    private fun works(place: String) = compose.onNodeWithText("Working in $place", substring = true).assertExists()

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
    }

    @Test
    fun `pairing by code leads to the workspace`() {
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        address.performTextInput(FakeLink.ADDRESS)
        code.performTextInput("k7m")
        settle()
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        code.performTextInput("4pq")
        settle()
        compose.onNodeWithText("Pair").assertIsEnabled()

        compose.onNodeWithText("Pair").performClick()
        settle(100)
        sees("Connecting to ${FakeLink.ADDRESS}")
        settle(FakeLink.SEARCH_MS - FakeLink.CHECK_MS)
        sees("Checking the code")
        settle(FakeLink.CHECK_MS)
        sees("Paired with MacBook Pro")
        tap("Show my tabs")
        settle(FakeLink.SNAPSHOT_MS)
        sees("One agent is waiting")
    }

    @Test
    fun `an unreachable Mac can be tried at another address`() {
        address.performTextInput("macbook")
        code.performTextInput(FakeLink.NO_ANSWER_CODE)
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("Can’t reach your Mac")

        sees("We couldn’t find your Mac.")
        back()
        // What was typed is still there to be corrected.
        sees("macbook")
        address.performTextReplacement("mac")
        code.performTextInput("K7M4PQ")
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("Paired with MacBook Pro")
    }

    private val leaving = listOf(
        Scene.Searching,
        Scene.Checking,
        Scene.NotAnswering,
        Scene.WrongCode,
        Scene.CodeExpired,
        Scene.NoNetwork,
        Scene.TailscaleOff,
        Scene.OtherVersion,
        Scene.Paired,
    )

    @Test
    fun `back leads out of every pairing screen`() {
        for (scene in leaving) {
            show(scene)
            back()
            sees("Your Mac’s terminal, in your hand")
        }
    }

    @Test
    fun `a wrong code is typed again`() {
        address.performTextInput("mac")
        code.performTextInput(FakeLink.WRONG_CODE)
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("That code didn’t work")
        sees("Wrong or expired code. 3 tries left.")
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        code.performTextInput("K7M4PQ")
        settle()
        tap("Pair")
        settle(FakeLink.SEARCH_MS)
        sees("Paired with MacBook Pro")
    }

    @Test
    fun `a wrong code can be scanned instead`() {
        show(Scene.WrongCode)
        tap("Scan the code instead")
        sees("Point at the code")
    }

    @Test
    fun `a phone without a network is sent to its settings`() {
        show(Scene.NoNetwork)
        sees("Your phone is offline")
        tap("Open network settings")
        assertEquals(Settings.ACTION_WIRELESS_SETTINGS, shadowOf(compose.activity).nextStartedActivity?.action)
    }

    @Test
    fun `after unpairing there is no Mac, and one can be paired`() {
        show(Scene.NothingWaiting)
        show(Scene.NoMac)
        settle(FakeLink.CHANGE_MS)
        sees("No Mac paired")
        tap("Pair a Mac")
        sees("Your Mac’s terminal, in your hand")
        back()
        sees("No Mac paired")
    }

    @Test
    fun `the first tab opens from the empty workspace`() {
        show(Scene.NoTabs)
        sees("No tabs open")
        tap("New tab")
        settle(FakeLink.CHANGE_MS)
        sees("1 tab")
    }

    @Test
    fun `an old NyX on the Mac says how to update it`() {
        show(Scene.VersionMismatch)
        sees("This app needs NyX 2.4 or later. Your Mac has 2.2.")
        tap("Show me how")
        tap("Done")
        tap("Try again")
        settle(FakeLink.RECONNECT_MS)
        sees("All quiet")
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
    fun `without Tailscale that is what the screens lead to`() {
        show(Scene.TailscaleOff)
        sees("Turn on Tailscale")
        show(Scene.ReconnectingTailscaleOff)
        sees("Tailscale is off on this phone.")
        tap("Open Tailscale")
        assertEquals("market://details?id=com.tailscale.ipn", shadowOf(compose.activity).nextStartedActivity?.dataString)
    }

    @Test
    fun `a Mac that does not know the phone can be paired again, or tried again`() {
        show(Scene.NotKnown)
        sees("This Mac no longer knows this phone")
        tap("Pair again")
        sees("Your Mac’s terminal, in your hand")
        back()
        sees("This Mac no longer knows this phone")
        tap("Try again")
        settle(FakeLink.RECONNECT_MS)
        sees("All quiet")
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
        // Its model stands behind that, so the place is left out.
        sees("Working")
        sees("Editing timeout.test.ts…")
        compose.onNodeWithContentDescription("Terminal").performClick()
        settle()
        compose.onNodeWithContentDescription("Opening the terminal").assertExists()
        works("web")
        compose.onNodeWithContentDescription("Chat").performClick()
        settle()
        sees("Editing timeout.test.ts…")
        sees("Working")
        show(Scene.Reconnecting)
        sees("Last seen working")
        tap("Retry")
        settle(FakeLink.RECONNECT_MS)
        sees("Working")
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
        sees("Editing timeout.test.ts…")
        sees("Try again")
    }

    @Test
    fun `a pane leads to its terminal, and back`() {
        show(Scene.AgentWaiting)
        compose.onNodeWithText("dev server", useUnmergedTree = true).performClick()
        settle()
        compose.onNodeWithContentDescription("Opening the terminal").assertExists()
        settle(1_000)
        compose.onNodeWithContentDescription("Terminal").assertExists()
        sees("api-server")
        back()
        sees("One agent is waiting")
        tap("See terminal")
        compose.onNode(hasText("claude") and isSelectable()).assertIsSelected()
    }

    /** Before the page has faded away, where it still takes taps. */
    private fun twice(node: () -> SemanticsNodeInteraction) {
        repeat(2) { node().performClick() }
        settle()
    }

    @Test
    fun `two quick taps on Back leave one page`() {
        show(Scene.AgentWaiting)
        compose.onNodeWithText("dev server", useUnmergedTree = true).performClick()
        settle()
        twice { compose.onNodeWithContentDescription("Back") }
        sees("One agent is waiting")
        compose.onNode(hasText("Settings") and isSelectable()).performClick()
        settle()
        tap("Terminal text")
        twice { compose.onNodeWithContentDescription("Back") }
        sees("Terminal text")
    }

    @Test
    fun `two quick taps on a pane open it once`() {
        show(Scene.AgentWaiting)
        twice { compose.onNodeWithText("dev server", useUnmergedTree = true) }
        compose.onNodeWithContentDescription("Opening the terminal").assertExists()
        back()
        sees("One agent is waiting")
    }

    @Test
    fun `a new tab shows up in its window`() {
        show(Scene.NothingWaiting)
        // There a Mac has no more to offer than a tab. TabsFlowTest has the others.
        compose.runOnUiThread { link.features.value = Feature.entries.toSet() - Feature.NewTabs }
        settle()
        compose.onAllNodesWithText("New tab").onFirst().performClick()
        settle(FakeLink.CHANGE_MS)
        sees("3 tabs")
    }

    @Test
    fun `a dropped link keeps the workspace and comes back`() {
        show(Scene.AgentWaiting)
        show(Scene.Reconnecting)
        compose.onNode(hasText("Mac offline. This is how it was at", substring = true)).assertExists()
        sees("api-server")
        compose.onNodeWithText("One agent is waiting").assertDoesNotExist()
        compose.onNodeWithText("Answer").assertIsNotEnabled()
        tap("Retry")
        settle(FakeLink.RECONNECT_MS)
        compose.onNodeWithText("Retry").assertDoesNotExist()
        compose.onNodeWithText("Answer").assertIsEnabled()
    }
}
