package dev.nyx.android.voice

import android.Manifest
import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.design.NyxTheme
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class VoiceSheetTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var dismissed = 0
    private val speech = object : SpeechInput {
        var open = false
        override val state = MutableStateFlow(SpeechState())
        override fun start() {
            open = true
            state.value = SpeechState(SpeechState.Phase.Listening)
        }

        override fun stop() {
            open = false
        }
    }

    @Before
    fun allow() = shadowOf(ApplicationProvider.getApplicationContext<Application>()).grantPermissions(Manifest.permission.RECORD_AUDIO)

    private fun show() {
        compose.setContent { NyxTheme { VoiceSheet({}, { dismissed++ }, speech = speech) } }
        compose.waitForIdle()
    }

    @Test
    fun `the microphone is let go when the app is left`() {
        show()
        assertEquals(true, speech.open)
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        assertEquals(false, speech.open)
        assertEquals(1, dismissed)
    }

    @Test
    fun `what was heard to the end is still there after a look at another app`() {
        show()
        speech.state.value = SpeechState(SpeechState.Phase.Heard, "git status")
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        assertEquals(0, dismissed)
    }
}
