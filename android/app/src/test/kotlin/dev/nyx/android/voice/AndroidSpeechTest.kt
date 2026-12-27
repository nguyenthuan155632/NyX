package dev.nyx.android.voice

import android.app.Application
import android.content.ComponentName
import android.content.IntentFilter
import android.speech.RecognitionService
import android.speech.SpeechRecognizer
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowSpeechRecognizer
import java.util.Locale

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AndroidSpeechTest {
    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val speech = AndroidSpeech(app, Locale.forLanguageTag("vi-VN"))

    @Before
    fun `a phone with both kinds`() {
        ShadowSpeechRecognizer.setIsOnDeviceRecognitionAvailable(true)
        val service = ComponentName("some.speech", "some.speech.Service")
        shadowOf(app.packageManager).addServiceIfNotPresent(service)
        shadowOf(app.packageManager).addIntentFilterForService(service, IntentFilter(RecognitionService.SERVICE_INTERFACE))
    }

    private fun fails(error: Int) = shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer()).triggerOnError(error)

    @Test
    fun `a language that is not on the phone goes to the other recogniser, once`() {
        speech.start()
        val first = ShadowSpeechRecognizer.getLatestSpeechRecognizer()
        fails(SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE)
        assertNotSame(first, ShadowSpeechRecognizer.getLatestSpeechRecognizer())
        assertEquals(SpeechState.Phase.Starting, speech.state.value.phase)
        fails(SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED)
        assertEquals(SpeechState.Phase.Failed, speech.state.value.phase)
    }

    @Test
    fun `another failure stays one`() {
        speech.start()
        fails(SpeechRecognizer.ERROR_AUDIO)
        assertEquals(SpeechState.Phase.Failed, speech.state.value.phase)
    }
}
