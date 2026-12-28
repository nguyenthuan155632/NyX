package dev.nyx.android

import android.Manifest
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.notify.OpenRequest
import dev.nyx.android.screens.FOLDABLE
import dev.nyx.android.screens.LARGE_TABLET
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** What stands in the place of a pane that is no terminal for the phone: a web page, or one kept on the Mac. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class PaneFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        show(Scene.NothingWaiting)
        settle(1_000)
    }

    private fun show(scene: Scene) {
        compose.runOnUiThread { container.sampleLink().show(scene) }
        settle()
    }

    private fun settle(millis: Long = 700) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(4) {
            // The pictures are drawn and decoded beside the main thread.
            Thread.sleep(60)
            // What a link changed: Compose hands that on by itself only in the first test of the process.
            Snapshot.sendApplyNotifications()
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

    private fun seesNo(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    private fun seesNoWay() {
        for (way in listOf("Look at what it works on", "Terminal", "Chat")) compose.onNodeWithContentDescription(way).assertDoesNotExist()
    }

    private fun open(request: OpenRequest) {
        compose.runOnUiThread { container.notices.request.value = request }
        settle()
    }

    private fun picture(name: String) = compose.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun `a pane that is kept on the Mac says so, and offers nothing that would be refused`() {
        show(Scene.AgentKept)
        sees("It needs an answer on the Mac, where this pane is kept")
        seesNo("Answer")
        seesNo("See terminal")
        open(OpenRequest.Agent(1, 1, 11))
        sees("Kept on the Mac")
        seesNoWay()
        open(OpenRequest.Terminal(1, 1, 11))
        sees("Kept on the Mac")
        seesNoWay()
        show(Scene.NothingWaiting)
        seesNo("Kept on the Mac")
    }

    @Test
    fun `a conversation whose pane is closed stays to be read, under its name`() {
        open(OpenRequest.Agent(1, 1, 11))
        seesNo("Closed")
        show(Scene.NoTabs)
        sees("Closed")
        sees("The pane of claude was closed. You can still read what was said.")
        seesNoWay()
        picture("agent-pane-closed")
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `beside the tabs a kept pane has no way to its terminal`() {
        show(Scene.AgentKept)
        sees("Kept on the Mac")
        seesNo("Full screen")
        seesNo("Conversation")
        picture("foldable-kept")
    }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `a web page is shown beside the tabs of a foldable`() {
        // Its row is under the end of the list, where no tap reaches it.
        compose.onNodeWithText("Checkout").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        compose.onNodeWithContentDescription("Picture of Checkout").assertExists()
        sees("Type here")
        picture("foldable-tabs-and-page")
        tap("Full screen")
        seesNo("Window 1")
        compose.onNodeWithContentDescription("Picture of Checkout").assertExists()
    }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun `a web page is live in its place in the split of a tablet once it is chosen`() {
        compose.onNodeWithText("web").performClick()
        settle()
        compose.onNodeWithContentDescription("Picture of Checkout").assertDoesNotExist()
        // Its row is among the tabs too.
        compose.onAllNodesWithText("Checkout").onLast().performClick()
        settle()
        compose.onNodeWithContentDescription("Picture of Checkout").assertExists()
        picture("tablet-page-in-the-split")
    }
}
