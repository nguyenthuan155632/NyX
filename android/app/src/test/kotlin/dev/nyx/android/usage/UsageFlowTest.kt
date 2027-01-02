package dev.nyx.android.usage

import android.Manifest
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.Feature
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.FakeUsageLink
import dev.nyx.android.sampleLink
import dev.nyx.android.screens.FOLDABLE
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.settle
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** From the workspace to how much is used, with the sample Mac behind the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class UsageFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val mac get() = container.usage as FakeUsageLink
    private val entry get() = compose.onNodeWithContentDescription("Usage of the agents")
    private val refresh get() = compose.onNodeWithContentDescription("Refresh")

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        pause()
    }

    private fun pause(millis: Long = FakeLink.CHANGE_MS + 200) = compose.settle(millis)

    private fun open() {
        entry.performClick()
        pause()
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertIsDisplayed()

    private fun gone(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    @Test
    fun `it opens from the workspace, is seen anew and left again`() {
        open()
        sees("Usage")
        sees("Claude Code")
        sees("Updated 3 min ago")
        sees("Max plan")
        sees("12%")
        sees("Opus · 7d")
        sees("As it was 2 h ago")
        sees("From the status line on your Mac: as new as the agent’s last turn.")
        sees("Codex is not signed in on the Mac with a ChatGPT account: run codex login there.")
        refresh.performClick()
        // Too short for an answer.
        Snapshot.sendApplyNotifications()
        compose.mainClock.advanceTimeBy(50)
        refresh.assertIsNotEnabled()
        refresh.performClick()
        pause()
        assertEquals(listOf(false, true), mac.asked)
        refresh.assertIsEnabled()
        sees("Updated just now")
        gone("As it was 2 h ago")
        gone("From the status line on your Mac: as new as the agent’s last turn.")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        entry.assertIsDisplayed()
    }

    @Test
    fun `when nothing is read it can be tried again`() {
        mac.refusal = "NyX is busy"
        open()
        sees("Can’t read the usage")
        sees("Couldn’t read the usage: NyX is busy.")
        compose.onNodeWithText("Try again").performClick()
        pause()
        sees("Max plan")
        assertEquals(listOf(false, false), mac.asked)
    }

    @Test
    fun `when there is nothing newer, that is said over what is known`() {
        open()
        mac.refusal = "NyX is busy"
        refresh.performClick()
        pause()
        sees("Couldn’t read the usage: NyX is busy.")
        sees("12%")
    }

    @Test
    fun `without the Mac what was read stays, and it is read again when the Mac is back`() {
        open()
        compose.runOnUiThread { container.sampleLink().show(Scene.Reconnecting) }
        pause()
        sees("12%")
        sees("Retry")
        refresh.assertIsNotEnabled()
        val before = mac.asked.size
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        pause()
        gone("Retry")
        assertEquals(before + 1, mac.asked.size)
    }

    @Test
    fun `without the Mac and with nothing read, it says so`() {
        compose.runOnUiThread { container.sampleLink().show(Scene.Reconnecting) }
        pause()
        open()
        sees("Not read yet")
        assertEquals(emptyList<Boolean>(), mac.asked)
    }

    /** What waits on the page goes by the clock of the composition. */
    private fun later(millis: Long) {
        compose.mainClock.advanceTimeBy(millis)
        pause()
    }

    private fun used(percent: Int, resetsAt: Long, now: Long?) =
        Usage(listOf(ProgramUsage("claude", listOf(UsageWindow(300, percent, resetsAt)), ProgramUsage.ACCOUNT, 900)), now)

    /** The Mac leaves it out as soon as it is over there. */
    @Test
    fun `a window that is over is unknown, and is asked for again each minute until the Mac has the next one`() {
        mac.told = used(88, 1_000, now = 1_000)
        open()
        pause()
        sees("?")
        gone("88%")
        assertEquals("not at once", listOf(false), mac.asked)
        later(60_000)
        assertEquals(listOf(false, false), mac.asked)
        mac.told = used(2, 90_000, now = 1_060)
        later(60_000)
        sees("2%")
        assertEquals(listOf(false, false, false), mac.asked)
        later(120_000)
        assertEquals("nothing is over any more", 3, mac.asked.size)
    }

    @Test
    fun `it is not asked for again while the page is out of view`() {
        mac.told = used(88, 1_000, now = 1_000)
        open()
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        later(180_000)
        assertEquals(listOf(false), mac.asked)
    }

    @Test
    fun `a clock that is wrong hides nothing`() {
        mac.told = used(88, 1_000 + 2 * 3_600 + 30, now = 1_000)
        open()
        sees("88%")
        sees("Resets in 2h")
        sees("Updated 1 min ago")
    }

    @Test
    fun `from an older Mac a window that seems to be over keeps its percentage`() {
        mac.told = used(88, 1_000, now = null)
        open()
        sees("88%")
        gone("?")
        gone("Begun anew, not known yet")
    }

    @Test
    fun `an empty list says so`() {
        mac.told = Usage()
        open()
        sees("Nothing to show")
    }

    @Test
    fun `a tap on the Mac leads to the settings`() {
        open()
        compose.onNodeWithContentDescription("connected", substring = true).performClick()
        pause()
        gone("Max plan")
        sees("Theme")
    }

    private fun onlyWithTheFeature() {
        entry.assertIsDisplayed()
        compose.runOnUiThread { container.sampleLink().features.value = Feature.entries.toSet() - Feature.Usage }
        pause()
        entry.assertDoesNotExist()
        compose.runOnUiThread { container.sampleLink().features.value = null }
        pause()
        entry.assertDoesNotExist()
    }

    @Test
    fun `a Mac without it has no button`() = onlyWithTheFeature()

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun `nor on a phone on its side`() = onlyWithTheFeature()

    @Test
    @Config(qualifiers = FOLDABLE)
    fun `nor on a foldable`() = onlyWithTheFeature()

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun `nor on a tablet`() = onlyWithTheFeature()
}
