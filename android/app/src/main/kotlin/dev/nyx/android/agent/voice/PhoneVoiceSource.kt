package dev.nyx.android.agent.voice

import dev.nyx.android.voice.SpeechInput
import dev.nyx.android.voice.SpeechState.Phase
import dev.nyx.android.voice.hint
import dev.nyx.android.voice.languageName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import java.util.Locale

/** The speech recognition of the phone, for a reply in plain words. [spoken] is the language chosen just now. */
class PhoneVoiceSource(
    private val scope: CoroutineScope,
    private val spoken: () -> Locale,
    private val listener: (Locale) -> SpeechInput,
) : VoiceSource {
    override val language: String get() = languageName(spoken())
    override val needsMicrophone = true

    private val _listening = MutableStateFlow(false)
    override val listening: StateFlow<Boolean> = _listening.asStateFlow()

    private val _problem = MutableStateFlow<String?>(null)
    override val problem: StateFlow<String?> = _problem.asStateFlow()

    private val _transcript = MutableStateFlow("")
    override val transcript: StateFlow<String> = _transcript.asStateFlow()

    private val _level = MutableStateFlow(0f)
    override val level: StateFlow<Float> = _level.asStateFlow()

    private var speech: SpeechInput? = null
    private var hearing: Job? = null

    override fun start() {
        stop()
        val speech = listener(spoken()).also { this.speech = it }
        speech.start()
        hearing = scope.launch {
            speech.state.collect { now ->
                val open = now.phase == Phase.Starting || now.phase == Phase.Listening
                _listening.value = open
                _transcript.value = now.text
                _level.value = if (open) now.levels.lastOrNull() ?: 0f else 0f
                _problem.value = if (open || now.phase == Phase.Heard) null else now.phase.hint()
            }
        }
    }

    override fun stop() {
        hearing?.cancel()
        hearing = null
        speech?.stop()
        speech = null
        _listening.value = false
        _level.value = 0f
    }
}
