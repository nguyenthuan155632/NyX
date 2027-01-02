package dev.nyx.android

import android.Manifest
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.notify.OpenRequest
import org.junit.Assert.assertEquals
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

/** Walks to the pictures of the Mac and to what it sent, in the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class LookFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        settle(1_000)
    }

    private fun settle(millis: Long = 700) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(4) {
            // The pictures are drawn and decoded beside the main thread.
            Thread.sleep(60)
            compose.mainClock.advanceTimeBy(400)
            ShadowLooper.idleMainLooper(250, TimeUnit.MILLISECONDS)
        }
        compose.mainClock.advanceTimeBy(100)
    }

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        settle()
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertExists()

    /** A picture is decoded beside the main thread, which takes longer on a computer that is busy. */
    private fun seesPicture(described: String) {
        repeat(20) {
            if (compose.onAllNodesWithContentDescription(described).fetchSemanticsNodes().isNotEmpty()) return
            settle(200)
        }
        compose.onNodeWithContentDescription(described).assertExists()
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
    }

    private fun toPage() {
        // By hand: the clock stands still, and a scroll by the test itself would wait for it.
        compose.onAllNodes(hasScrollToNodeAction()).onFirst().performTouchInput { swipeUp() }
        settle()
        tap("Checkout")
    }

    @Test
    fun `a web page opens as its picture, and can be tapped and typed into`() {
        toPage()
        seesPicture("Picture of Checkout")
        compose.onNodeWithContentDescription("Picture of Checkout").performTouchInput { click() }
        settle()
        compose.onNodeWithContentDescription("Type it").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Type into the page").performTextInput("PAPER10")
        settle()
        compose.onNodeWithContentDescription("Type it").performClick()
        settle()
        sees("Type here")
        back()
        sees("Look at the Mac")
    }

    @Test
    fun `a text that was lost with the connection is told as that once the Mac is back`() {
        toPage()
        compose.onNodeWithContentDescription("Type into the page").performTextInput("PAPER10")
        settle()
        compose.onNodeWithContentDescription("Type it").performClick()
        compose.runOnUiThread { container.sampleLink().show(Scene.Reconnecting) }
        settle()
        compose.mainClock.advanceTimeBy(8_000)
        settle()
        sees("Mac offline. This is the last picture.")
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        // The next picture is asked for after a while, and then drawn.
        repeat(3) { settle(3_000) }
        compose.onNodeWithText("PAPER10").assertExists()
        sees("The connection was lost.")
        compose.mainClock.advanceTimeBy(8_000)
        settle()
        compose.onNodeWithText("The connection was lost.").assertDoesNotExist()
    }

    @Test
    fun `everything there is can be looked at, and the Mac says why not`() {
        tap("Look at the Mac")
        listOf("Pages", "Windows", "Screens").forEach(::sees)
        tap("Built-in display")
        seesPicture("Picture of Built-in display")
        sees("View only")
        tap("Built-in display")
        tap("Studio Display")
        sees(FakeLookLink.NOT_ALLOWED)
        sees("Try again")
        back()
        sees("Pages")
    }

    @Test
    fun `the eye leads from an agent to the page of its tab`() {
        compose.runOnUiThread { container.notices.request.value = OpenRequest.Agent(1, 2, 21) }
        settle()
        compose.onNodeWithContentDescription("Look at what it works on").performClick()
        settle()
        seesPicture("Picture of Checkout")
        back()
        compose.onNodeWithContentDescription("Look at what it works on").assertExists()
    }

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-xhdpi")
    fun `on a tablet the page is shown beside the conversation, and gives way to the terminal again`() {
        compose.runOnUiThread { container.notices.request.value = OpenRequest.Agent(1, 2, 21) }
        settle()
        compose.onNodeWithContentDescription("Picture of Checkout").assertDoesNotExist()
        compose.onNodeWithContentDescription("Look at what it works on").performClick()
        settle()
        seesPicture("Picture of Checkout")
        compose.onNodeWithText("Terminal").assertDoesNotExist()
        compose.onRoot().captureRoboImage("build/outputs/roborazzi/look-beside-agent.png")
        compose.onNodeWithContentDescription("Look at what it works on").performClick()
        settle()
        compose.onNodeWithContentDescription("Picture of Checkout").assertDoesNotExist()
    }

    @Test
    fun `what the Mac sent leads to its picture and its pane, and can be cleared`() {
        tap("Checkout, narrow")
        sees("What the Mac sent")
        assertTrue(container.notices.notes.open)
        compose.onAllNodes(hasContentDescription("Checkout, narrow")).onFirst().performClick()
        settle()
        compose.onNodeWithContentDescription("Close").performClick()
        settle()
        tap("dev server in api-server")
        compose.onNodeWithContentDescription("Look at what it works on").assertExists()
        assertEquals(false, container.notices.notes.open)
        back()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Clear all").performClick()
        compose.waitForIdle()
        compose.onAllNodes(hasText("Clear all"))[1].performClick()
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        settle()
        sees("Nothing sent yet")
    }
}
