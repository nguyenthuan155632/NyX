package dev.nyx.android

import android.Manifest
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.notify.OpenRequest
import dev.nyx.android.screens.settle
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** From the conversation of an agent to a new one like it, with the sample Mac behind the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class NewSessionFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val tabs get() = container.link.workspace.value!!.windows.sumOf { it.tabs.size }

    @Before
    fun openTheAgent() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { container.sampleLink().show(Scene.NothingWaiting) }
        settle()
        compose.runOnUiThread { container.notices.request.value = OpenRequest.Agent(1, 1, 11) }
        settle(FakeAgentSession.READ_MS + 200)
    }

    private fun settle(millis: Long = 100) = compose.settle(millis)

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
    }

    private fun startSession() {
        compose.onNodeWithContentDescription("Add").performClick()
        settle()
        compose.onNodeWithText("New session").performClick()
        settle()
    }

    private fun sees(text: String) = compose.onNodeWithText(text, substring = true).assertIsDisplayed()

    @Test
    fun `it leads to the new session, and back from there to the tabs`() {
        val before = tabs
        startSession()
        sees("Starting a new session…")
        settle(FakeAgentLink.START_MS + 500)
        settle(FakeAgentSession.READ_MS + 200)
        assertEquals(before + 1, tabs)
        compose.onNodeWithText("Starting a new session…").assertDoesNotExist()
        sees("Ask claude")
        back()
        sees("Window 1")
    }

    @Test
    fun `who went back meanwhile stays there`() {
        startSession()
        back()
        sees("Window 1")
        settle(FakeAgentLink.START_MS + 500)
        sees("Window 1")
        sees("The new session is open in its own tab.")
    }
}
