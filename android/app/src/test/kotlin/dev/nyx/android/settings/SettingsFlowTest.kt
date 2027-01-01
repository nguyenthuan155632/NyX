package dev.nyx.android.settings

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.sampleLink
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.notify.NoticeLinks
import dev.nyx.android.notify.OpenRequest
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

/** The settings and the notification pages in the real activity, with the fake Mac behind it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class SettingsFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val app = ApplicationProvider.getApplicationContext<NyxApplication>()
    private val link = app.container.sampleLink()
    private val stored get() = app.container.settings.settings.value

    @Before
    fun holdTheClock() {
        compose.mainClock.autoAdvance = false
        settle()
    }

    private fun allow(allowed: Boolean) {
        val notifications = shadowOf(app.getSystemService(NotificationManager::class.java))
        notifications.setNotificationsEnabled(allowed)
        if (allowed) shadowOf(app as Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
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

    private fun openSettings(scene: Scene = Scene.NothingWaiting) {
        allow(true)
        show(scene)
        tap("Settings")
    }

    @Test
    fun `the theme is chosen and remembered`() {
        openSettings()
        tap("Theme")
        compose.onNode(hasText("Same as phone") and isSelected()).assertExists()
        tap("Dark")
        compose.onNode(hasText("Dark") and isSelected()).assertExists()
        assertEquals(ThemeChoice.Dark, stored.theme)
        tap("Clothesline")
        compose.onNode(hasText("Clothesline") and isSelected()).assertExists()
        assertEquals(ThemeChoice.Clothesline, stored.theme)
    }

    @Test
    fun `the last of the themes is reached by scrolling`() {
        openSettings()
        tap("Theme")
        compose.onNodeWithText("Shift").assertIsNotDisplayed()
        compose.onNodeWithText("Clothesline").performTouchInput { swipe(center, center - Offset(0f, 1_000f)) }
        settle()
        compose.onNodeWithText("Shift").assertIsDisplayed()
        tap("Shift")
        compose.onNode(hasText("Shift") and isSelected()).assertIsDisplayed()
        assertEquals(ThemeChoice.Shift, stored.theme)
    }

    @Test
    fun `smooth scrolling is on until it is turned off`() {
        openSettings()
        assertTrue(stored.smoothScrolling)
        tap("Smooth scrolling")
        assertFalse(stored.smoothScrolling)
    }

    @Test
    fun `the terminal text follows its page`() {
        openSettings()
        tap("Terminal text")
        tap("Follow theme")
        tap("Roboto Mono")
        assertEquals(TerminalText(12.5f, TerminalColours.FollowTheme, TerminalFont.RobotoMono), stored.terminal)
        back()
        sees("Roboto Mono, 12.5 pt, follows the theme")
        tap("Terminal text")
        tap("No Mark Left Behind")
        assertEquals(TerminalFont.NoMarkLeftBehind, stored.terminal.font)
        back()
        sees("No Mark Left Behind, 12.5 pt, follows the theme")
    }

    @Test
    fun `keys are added, moved, taken out and put back`() {
        openSettings()
        tap("Key row")
        compose.onNodeWithContentDescription("Add Control C").performScrollTo().performClick()
        settle()
        assertEquals(Key.CtrlC, stored.keyRow.keys.last())

        compose.onNodeWithContentDescription("Escape").performClick()
        settle()
        tap("Move right")
        assertEquals(listOf(Key.Tab, Key.Esc), stored.keyRow.keys.take(2))
        tap("Take it out")
        assertFalse(Key.Esc in stored.keyRow.keys)

        compose.onNodeWithText("Back to the standard keys").performScrollTo().performClick()
        settle()
        assertEquals(Key.Standard, stored.keyRow.keys)
    }

    @Test
    fun `a held key is dragged to its new place`() {
        openSettings()
        tap("Key row")
        compose.onNodeWithContentDescription("Escape").performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(800)
        compose.onNodeWithContentDescription("Escape").performTouchInput {
            moveBy(Offset(width * 1.2f, 0f))
            moveBy(Offset(width * 1.1f, 0f))
        }
        settle(50)
        compose.onNodeWithContentDescription("Escape").performTouchInput { up() }
        settle()
        assertEquals(listOf(Key.Tab, Key.Ctrl, Key.Esc, Key.Alt), stored.keyRow.keys.take(4))
        // Letting go is not a tap.
        compose.onNodeWithText("Escape key").assertDoesNotExist()
    }

    @Test
    fun `the notification choices are switches`() {
        openSettings()
        tap("Notifications")
        compose.onNodeWithText("An agent finishes").assertIsOn().performClick()
        settle()
        compose.onNodeWithText("An agent finishes").assertIsOff()
        assertFalse(stored.notifications.finishes)
    }

    @Test
    fun `the Mac is shown, kept, and unpaired`() {
        openSettings()
        tap("MacBook Pro")
        sees("macbook-pro, 100.64.0.12")
        tap("Keep the Mac’s size")
        assertEquals(PaneSize.KeepMac, stored.paneSize)
        tap("Unpair this Mac")
        sees("Unpair MacBook Pro?")
        tap("Keep it")
        tap("Unpair this Mac")
        tap("Unpair")
        assertEquals(LinkState.Unpaired, link.state.value)
        sees("No Mac paired")
        tap("Pair a Mac")
        sees("Your Mac’s terminal, in your hand")
    }

    @Test
    fun `another Mac needs the first one unpaired`() {
        openSettings()
        tap("Pair another Mac")
        sees("One Mac at a time")
        tap("Show MacBook Pro")
        sees("Unpair this Mac")
    }

    @Test
    fun `a dropped link is connecting, and can be tried again`() {
        openSettings()
        show(Scene.Reconnecting)
        sees("Connecting")
    }

    @Test
    fun `notifications are asked for once, and only after pairing`() {
        allow(false)
        compose.onNodeWithText("Allow notifications").assertDoesNotExist()
        show(Scene.AgentWaiting)
        sees("Hear when an agent needs you")
        tap("Not now")
        assertTrue(stored.askedToNotify)
        sees("One agent is waiting")
        tap("Settings")
        sees("Not allowed on this phone")
        tap("Notifications")
        sees("Android doesn’t let NyX notify you yet.")
    }

    @Test
    fun `a tapped notification leads to its agent, and back to the workspace`() {
        allow(true)
        show(Scene.AgentWaiting)
        follow(OpenRequest.Agent(1, 1, 11))
        settle(FakeAgentSession.READ_MS)
        sees("claude wants to run a command")
        assertEquals(11L, app.container.notices.openPane.value)
        // Its terminal is still the same pane.
        compose.onNodeWithContentDescription("Terminal").performClick()
        settle()
        compose.onNodeWithContentDescription("Opening the terminal").assertExists()
        assertEquals(11L, app.container.notices.openPane.value)
        back()
        assertEquals(11L, app.container.notices.openPane.value)
        back()
        assertNull(app.container.notices.openPane.value)
        sees("One agent is waiting")
    }

    @Test
    fun `a tapped notification of a command leads to its terminal`() {
        allow(true)
        show(Scene.NothingWaiting)
        follow(OpenRequest.Terminal(1, 1, 12))
        sees("dev server")
        assertEquals(12L, app.container.notices.openPane.value)
    }

    private fun follow(request: OpenRequest) {
        val intent = NoticeLinks.openIntent(app, request)
        compose.runOnUiThread { app.container.notices.request.value = NoticeLinks.openRequest(intent) }
        settle()
    }
}
