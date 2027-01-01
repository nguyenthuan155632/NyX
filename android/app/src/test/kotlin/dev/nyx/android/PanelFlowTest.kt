package dev.nyx.android

import android.Manifest
import android.app.NotificationManager
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeRight
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** Walks through the Git panel and the findings in the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class PanelFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val link get() = (compose.activity.application as NyxApplication).container.sampleLink()

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        shadowOf(compose.activity.getSystemService(NotificationManager::class.java)).setNotificationsEnabled(true)
        compose.mainClock.autoAdvance = false
        show(Scene.NothingWaiting)
        settle(1_000)
    }

    private fun settle(millis: Long = 700) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(4) {
            // What a link changed: Compose hands that on by itself only in the first test of the process.
            Snapshot.sendApplyNotifications()
            compose.mainClock.advanceTimeBy(400)
            ShadowLooper.idleMainLooper(250, TimeUnit.MILLISECONDS)
        }
        compose.mainClock.advanceTimeBy(100)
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
    private fun seesNo(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
    }

    @Test
    fun `a file is staged by its button and by a swipe`() {
        tap("Changes")
        sees("Commit 2 files")
        compose.onNodeWithContentDescription("Stage src/auth/clock.ts").performClick()
        settle()
        sees("Commit 3 files")
        compose.onNodeWithContentDescription("Unstage src/auth/clock.ts").assertExists()
        compose.onNode(hasText("session.ts")).performTouchInput { swipeRight() }
        settle()
        sees("Commit 2 files")
        tap("Stage all")
        sees("Commit 5 files")
        tap("Unstage all")
        compose.onNodeWithText("Stage a file to commit").assertIsNotEnabled()
    }

    @Test
    fun `a diff opens, goes on to the next file and closes`() {
        tap("Changes")
        compose.onNode(hasText("timeout.ts")).performClick()
        settle()
        sees("1 of 5")
        sees("Line 28, startRefresh")
        // The destinations make room for it.
        seesNo("Settings")
        compose.onNodeWithText("Previous").assertIsNotEnabled()
        tap("Next file")
        sees("2 of 5")
        tap("Scroll")
        compose.onNodeWithText("Scroll").assertIsSelected()
        tap("Unstage")
        sees("Stage")
        back()
        sees("Settings")
        sees("Commit 1 file")
        compose.onNode(hasText("timeout.ts")).performClick()
        settle()
        compose.onNodeWithText("Scroll").assertIsSelected()
    }

    @Test
    fun `a refused commit shows the words of git, and the next one goes through`() {
        tap("Changes")
        tap("Commit 2 files")
        val message = compose.onNodeWithContentDescription("Commit message")
        message.performTextReplacement("refuse this")
        settle()
        commitInSheet()
        sees("The commit didn’t go through")
        tap("Commit 2 files")
        compose.onNodeWithContentDescription("Commit message").performTextReplacement("Take this")
        settle()
        commitInSheet()
        seesNo("The commit didn’t go through")
        sees("Committed 2 files as 4f2a91c")
        seesNo("Staged")
    }

    /** The button of the sheet, not the one under it. */
    private fun commitInSheet() {
        compose.onAllNodes(hasText("Commit 2 files")).apply { this[fetchSemanticsNodes().lastIndex].performClick() }
        settle(1_000)
        settle()
    }

    @Test
    fun `without the Mac all can be read and nothing changed`() {
        tap("Changes")
        show(Scene.Reconnecting)
        compose.onNodeWithText("Commit when the Mac is back").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Stage src/auth/clock.ts").assertIsNotEnabled()
        compose.onNode(hasText("timeout.ts")).performClick()
        settle()
        sees("Line 28, startRefresh")
        compose.onNodeWithText("Unstage").assertIsNotEnabled()
        back()
        tap("Findings")
        sees("Mac offline. You can read, but not repair.")
        tap("Refresh can fire twice if the tab wakes up")
        compose.onNodeWithText("Ask an agent to repair").assertIsNotEnabled()
        tap("Retry")
        settle(FakeLink.RECONNECT_MS)
        compose.onNodeWithText("Ask an agent to repair").assertIsEnabled()
    }

    @Test
    fun `a finding is acknowledged, and another repaired by an agent`() {
        tap("Findings")
        tap("Negative delay hides a clock problem")
        sees("2 of 5")
        tap("Acknowledge")
        sees("Acknowledged")
        back()
        sees("Acknowledged 1")

        tap("Refresh can fire twice if the tab wakes up")
        tap("Ask an agent to repair")
        compose.onNodeWithText("codex").performClick()
        settle()
        tap("Send to codex")
        sees("Sent to codex")
        settle(FakeFindingsLink.REPAIR_MS)
        sees("Repaired")
        tap("See the repair")
        sees("What codex changed")
        back()
        sees("See the repair")
        back()
        tap("Repaired 2")
        seesNo("Negative delay hides a clock problem")
    }

    @Test
    fun `the bar counts the findings that are left`() {
        compose.onNodeWithText("4").assertExists()
        tap("Findings")
        tap("Refresh can fire twice if the tab wakes up")
        tap("Dismiss")
        back()
        compose.onNodeWithText("3").assertExists()
        compose.onNodeWithText("4").assertDoesNotExist()
    }

    @Test
    fun `a stale finding shows its lines then and now`() {
        tap("Findings")
        tap("Card form posts before validation")
        sees("Line 60, submit, at review time")
        tap("See lines now")
        sees("Line 60, submit")
        tap("See lines then")
        sees("Line 60, submit, at review time")
    }
}
