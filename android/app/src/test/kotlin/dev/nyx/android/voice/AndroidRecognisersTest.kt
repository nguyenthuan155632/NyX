package dev.nyx.android.voice

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.IntentFilter
import android.media.AudioManager
import android.speech.RecognitionService
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.voice.Recognisers.Place
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import org.robolectric.shadows.ShadowSpeechRecognizer
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AndroidRecognisersTest {
    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val audio = app.getSystemService(AudioManager::class.java)
    private val phone = AndroidRecognisers(app)
    private val muted get() = audio.isStreamMute(AudioManager.STREAM_MUSIC)

    private val told = mutableListOf<String>()
    private val hearing = object : Hearing {
        override fun ready() { told += "ready" }
        override fun louder(level: Float) = Unit
        override fun partial(text: String) { told += "partial $text" }
        override fun piece(text: String) { told += "piece $text" }
        override fun ended(text: String?) { told += "ended $text" }
        override fun failed(fault: Fault) { told += "failed $fault" }
    }

    @Before
    fun `a phone with both kinds`() {
        ShadowSpeechRecognizer.setIsOnDeviceRecognitionAvailable(true)
        val service = ComponentName("some.speech", "some.speech.Service")
        shadowOf(app.packageManager).addServiceIfNotPresent(service)
        shadowOf(app.packageManager).addIntentFilterForService(service, IntentFilter(RecognitionService.SERVICE_INTERFACE))
    }

    private val latest get() = shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer())

    @Test
    fun `it is asked for the language, and to work without the network only on the phone`() {
        for (place in Place.entries) {
            phone.open(place)?.start("vi-VN", again = false, hearing)
            val asked = latest.lastRecognizerIntent
            assertEquals("vi-VN", asked.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE))
            assertEquals("vi-VN", asked.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE_PREFERENCE))
            assertTrue("a Long would not be read", asked.getIntExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 0) > 0)
            assertEquals(place == Place.Phone, asked.getBooleanExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, false))
        }
    }

    @Test
    fun `it tells what Android says`() {
        phone.open(Place.Phone)?.start("en-US", again = false, hearing)
        ShadowLooper.idleMainLooper()
        val errors = mapOf(
            SpeechRecognizer.ERROR_NO_MATCH to Fault.Silence,
            SpeechRecognizer.ERROR_SPEECH_TIMEOUT to Fault.Silence,
            SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE to Fault.Language,
            SpeechRecognizer.ERROR_NETWORK to Fault.Network,
            SpeechRecognizer.ERROR_RECOGNIZER_BUSY to Fault.Busy,
            SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS to Fault.NotAllowed,
            SpeechRecognizer.ERROR_AUDIO to Fault.Broken,
        )
        errors.keys.forEach { latest.triggerOnError(it) }
        assertEquals(errors.values.map { "failed $it" }, told)
    }

    @Test
    fun `only a start in between is silenced, and not for long`() {
        val recogniser = checkNotNull(phone.open(Place.Network))
        recogniser.start("en-US", again = false, hearing)
        assertFalse(muted)
        recogniser.start("en-US", again = true, hearing)
        assertTrue(muted)
        ShadowLooper.idleMainLooper(2, TimeUnit.SECONDS)
        assertFalse("also when it never got ready", muted)
        recogniser.start("en-US", again = true, hearing)
        recogniser.close()
        assertFalse(muted)
    }

    @Test
    fun `an app that ended while it was silent undoes that at its next start`() {
        Hush(app).quiet()
        assertTrue(muted)
        Hush(app)
        assertFalse(muted)
        assertNull(app.getSharedPreferences("hush", Context.MODE_PRIVATE).all["muted"])
    }

    @Test
    fun `what the user silenced stays silent`() {
        audio.adjustStreamVolume(AudioManager.STREAM_MUSIC, AudioManager.ADJUST_MUTE, 0)
        Hush(app).run {
            quiet()
            over()
        }
        assertTrue(muted)
    }
}
