package dev.nyx.android.agent.voice

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.sin

/** Hears the sentence of the design, word by word, whatever is said. */
class FakeVoiceSource(private val scope: CoroutineScope) : VoiceSource {
    override val language = "English (US)"
    override val needsMicrophone = false
    override val problem: StateFlow<String?> = MutableStateFlow(null)

    private val _listening = MutableStateFlow(false)
    override val listening: StateFlow<Boolean> = _listening.asStateFlow()

    private val _transcript = MutableStateFlow("")
    override val transcript: StateFlow<String> = _transcript.asStateFlow()

    private val _level = MutableStateFlow(0f)
    override val level: StateFlow<Float> = _level.asStateFlow()

    private var hearing: Job? = null

    override fun start() {
        hearing?.cancel()
        _transcript.value = ""
        _listening.value = true
        hearing = scope.launch {
            val words = SENTENCE.split(' ')
            var tick = 0
            while (true) {
                delay(TICK_MS)
                tick++
                _level.value = 0.35f + 0.65f * abs(sin(tick * 0.9f) * sin(tick * 0.37f))
                _transcript.value = words.take(tick / TICKS_PER_WORD).joinToString(" ")
            }
        }
    }

    override fun stop() {
        hearing?.cancel()
        _level.value = 0f
        _listening.value = false
    }

    companion object {
        const val SENTENCE = "Not yet. Back up the staging database first, then ask me again."
        private const val TICK_MS = 80L
        private const val TICKS_PER_WORD = 4
    }
}
