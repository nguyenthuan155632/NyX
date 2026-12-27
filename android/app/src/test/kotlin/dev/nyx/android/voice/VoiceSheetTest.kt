package dev.nyx.android.voice

import android.Manifest
import android.app.Application
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.core.view.children
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.design.NyxTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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
    private val typed = mutableListOf<String>()
    private val speech = ScriptedSpeech()

    @Before
    fun allow() = shadowOf(ApplicationProvider.getApplicationContext<Application>()).grantPermissions(Manifest.permission.RECORD_AUDIO)

    private fun show(command: Boolean = false) {
        compose.setContent {
            NyxTheme { if (dismissed == 0) VoiceSheet({ typed += it }, { dismissed++ }, command = command, voice = speech.voice()) }
        }
        compose.waitForIdle()
    }

    private fun says(text: String) {
        speech.state.value = SpeechState(SpeechState.Phase.Listening, text)
        compose.waitForIdle()
    }

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    private fun leave() = compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)

    @Test
    fun `after Stop the words are in the field, once`() {
        show()
        says("sửa lỗi này")
        tap("Stop")
        assertEquals(listOf("sửa lỗi này"), typed)
        assertEquals(1, dismissed)
    }

    @Test
    fun `Cancel leaves the field as it was`() {
        show()
        says("never mind")
        tap("Cancel")
        assertEquals(emptyList<String>(), typed)
        assertFalse(speech.state.value.isOpen)
    }

    @Test
    fun `the microphone is let go when the app is left, and the words are kept`() {
        show()
        says("half a sentence")
        leave()
        assertFalse(speech.state.value.isOpen)
        assertEquals(listOf("half a sentence"), typed)
        assertEquals(1, dismissed)
    }

    @Test
    fun `words that waited to be read over are kept when the phone is turned, once`() {
        show()
        speech.state.value = SpeechState(SpeechState.Phase.Heard, "first", why = SpeechState.Why.Quiet)
        compose.waitForIdle()
        leave()
        assertEquals(listOf("first"), typed)
        assertEquals(1, dismissed)
    }

    @Test
    fun `a command stays to be read, also after a look at another app`() {
        show(command = true)
        says("git status")
        leave()
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        assertEquals(0, dismissed)
        assertEquals(emptyList<String>(), typed)
        tap("Type it")
        assertEquals(listOf("git status"), typed)
    }

    @Test
    fun `a command waits while the terminal cannot be typed into`() {
        val ready = mutableStateOf(true)
        val voice = speech.voice()
        compose.setContent {
            NyxTheme { if (dismissed == 0) VoiceSheet({ typed += it }, { dismissed++ }, command = true, ready = ready.value, voice = voice) }
        }
        compose.waitForIdle()
        says("git status")
        tap("Stop")
        ready.value = false
        compose.waitForIdle()
        tap("Type it")
        assertEquals(emptyList<String>(), typed)
        assertEquals(0, dismissed)
        ready.value = true
        compose.waitForIdle()
        tap("Type it")
        assertEquals(listOf("git status"), typed)
    }

    @Test
    fun `a command that was heard is still there after the phone was turned`() {
        // The voice outlives the activity, and the sheet is made anew.
        val turned = StateRestorationTester(compose)
        val voice = speech.voice()
        turned.setContent {
            NyxTheme { if (dismissed == 0) VoiceSheet({ typed += it }, { dismissed++ }, command = true, voice = voice) }
        }
        compose.waitForIdle()
        says("git status")
        turned.emulateSavedInstanceStateRestore()
        compose.waitForIdle()
        assertEquals(0, dismissed)
        assertFalse(speech.state.value.isOpen)
        tap("Type it")
        assertEquals(listOf("git status"), typed)
    }

    @Test
    fun `after the phone was turned while it listened the next sheet listens again`() {
        // The activity is stopped, keeps what it knows, and is made anew: nothing is drawn in between.
        val shown = mutableStateOf(true)
        lateinit var registry: SaveableStateRegistry
        var kept: Map<String, List<Any?>>? = null
        val voice = speech.voice()
        val there = mutableStateOf(true)
        compose.setContent {
            if (there.value) {
                registry = remember { SaveableStateRegistry(kept) { true } }
                CompositionLocalProvider(LocalSaveableStateRegistry provides registry) {
                    NyxTheme { if (shown.value) VoiceSheet({ typed += it }, { shown.value = false }, command = true, voice = voice) }
                }
            }
        }
        compose.waitForIdle()
        assertTrue(speech.state.value.isOpen)
        compose.mainClock.autoAdvance = false
        leave()
        kept = registry.performSave()
        compose.mainClock.autoAdvance = true
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        there.value = false
        compose.waitForIdle()
        there.value = true
        compose.waitForIdle()
        assertFalse(speech.state.value.isOpen)
        shown.value = true
        compose.waitForIdle()
        assertTrue(shown.value)
        assertTrue(speech.state.value.isOpen)
    }

    @Test
    fun `a sheet that is brought back without what was heard goes`() {
        val turned = StateRestorationTester(compose)
        val voice = speech.voice()
        turned.setContent {
            NyxTheme { if (dismissed == 0) VoiceSheet({ typed += it }, { dismissed++ }, command = true, voice = voice) }
        }
        compose.waitForIdle()
        turned.emulateSavedInstanceStateRestore()
        compose.waitForIdle()
        assertEquals(1, dismissed)
        assertEquals(emptyList<String>(), typed)
    }

    @Test
    fun `it says why it stopped, and goes on behind the words`() {
        show()
        speech.state.value = SpeechState(SpeechState.Phase.Heard, "first", why = SpeechState.Why.Quiet)
        compose.waitForIdle()
        compose.onNodeWithText("Nobody said anything for 2 minutes, so NyX stopped listening.").assertExists()
        assertEquals("read over first", emptyList<String>(), typed)
        tap("Go on")
        assertEquals("first", speech.state.value.text)
        assertTrue(speech.state.value.isOpen)
    }

    @Test
    fun `the screen stays on while it listens`() {
        show()
        assertTrue(speech.state.value.isOpen)
        assertTrue(kept())
        speech.stop()
        compose.waitForIdle()
        assertFalse(kept())
    }

    /** Whether a view keeps the screen on. */
    private fun kept(): Boolean {
        fun of(view: View): Boolean = view.keepScreenOn || (view as? ViewGroup)?.children?.any(::of) == true
        return of(compose.activity.window.decorView)
    }
}
