package dev.nyx.android.voice

import kotlinx.coroutines.flow.StateFlow

data class SpeechState(
    val phase: Phase = Phase.Starting,
    val text: String = "",
    /** How loud it was at the last few moments, from 0 to 1, the newest last. */
    val levels: List<Float> = emptyList(),
) {
    enum class Phase {
        Starting,
        Listening,

        /** The speaker has paused, and [SpeechState.text] is final. */
        Heard,
        NothingHeard,
        Failed,

        /** The phone has no speech recognition. */
        Missing,
    }

    fun louder(level: Float) = copy(levels = (levels + level.coerceIn(0f, 1f)).takeLast(BARS))

    companion object {
        /** How many moments the picture of the voice shows. */
        const val BARS = 28
    }
}

/** Listens and writes down what is said. */
interface SpeechInput {
    val state: StateFlow<SpeechState>

    /** From the beginning: what was heard before is gone. */
    fun start()

    /** Stops listening and lets go of the microphone. */
    fun stop()
}
