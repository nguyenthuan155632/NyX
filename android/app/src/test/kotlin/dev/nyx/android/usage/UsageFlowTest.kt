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
        sees("Opus")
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

    /** The Mac leaves it out the next time. This one says it again, which must not be asked for without end. */
    @Test
    fun `a window that is over is unknown, and is asked for again once`() {
        mac.told = Usage(listOf(ProgramUsage("claude", listOf(UsageWindow(300, 88, 1_000)), ProgramUsage.ACCOUNT, 900)))
        open()
        pause()
        pause()
        sees("?")
        gone("88%")
        assertEquals(listOf(false, false), mac.asked)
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
