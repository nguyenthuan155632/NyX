package dev.nyx.android.agent

import dev.nyx.android.R
import dev.nyx.android.agent.voice.PhoneVoiceSource
import dev.nyx.android.voice.SpeechInput
import dev.nyx.android.voice.SpeechState
import dev.nyx.android.voice.SpeechState.Phase
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

@OptIn(ExperimentalCoroutinesApi::class)
class PhoneVoiceSourceTest {
    private class Speech(val language: Locale) : SpeechInput {
        override val state = MutableStateFlow(SpeechState())
        var open = false
        override fun start() { open = true }
        override fun stop() { open = false }
    }

    private val opened = mutableListOf<Speech>()
    private var language = Locale.US

    private fun test(body: (PhoneVoiceSource) -> Unit) = runTest(UnconfinedTestDispatcher()) {
        body(PhoneVoiceSource(backgroundScope, { language }) { spoken -> Speech(spoken).also { opened += it } })
    }

    @Test
    fun `the words are taken as they are said`() = test { voice ->
        voice.start()
        assertTrue(voice.listening.value)
        opened.last().state.value = SpeechState(Phase.Heard, "back up first dash please")
        assertEquals("back up first dash please", voice.transcript.value)
        assertFalse(voice.listening.value)
        voice.stop()
        assertEquals("the words stay", "back up first dash please", voice.transcript.value)
        assertFalse(opened.last().open)
    }

    @Test
    fun `it says why it hears nothing, and starts afresh`() = test { voice ->
        voice.start()
        opened.last().state.value = SpeechState(Phase.Missing)
        assertEquals(R.string.voice_missing, voice.problem.value)
        voice.start()
        assertNull(voice.problem.value)
        assertFalse("the first one is closed", opened.first().open)
    }

    @Test
    fun `it listens in the language that is chosen when it starts`() = test { voice ->
        language = Locale.JAPAN
        voice.start()
        assertEquals(Locale.JAPAN, opened.last().language)
        assertEquals("Japanese (JP)", voice.language)
    }
}
