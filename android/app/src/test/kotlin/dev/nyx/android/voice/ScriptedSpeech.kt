package dev.nyx.android.voice

import dev.nyx.android.voice.SpeechState.Phase
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.Locale

/** Hears what a test says. */
class ScriptedSpeech(private val heard: String = "", private val levels: List<Float> = List(SpeechState.BARS) { 1f }) : SpeechInput {
    override val state = MutableStateFlow(SpeechState(Phase.NothingHeard))

    /** The languages it was started in. */
    val spoken = mutableListOf<String>()
    private var before = ""

    override fun start(language: String, keep: Boolean) {
        spoken += language
        before = if (keep) state.value.text else ""
        state.value = SpeechState(Phase.Listening, listOf(before, heard).filter { it.isNotEmpty() }.joinToString(" "), levels)
    }

    override fun finish() = stop()

    override fun stop() {
        if (state.value.isOpen) state.value = state.value.copy(phase = if (state.value.text.isEmpty()) Phase.NothingHeard else Phase.Heard)
    }

    fun voice() = Voice(this) { Locale.US }
}
