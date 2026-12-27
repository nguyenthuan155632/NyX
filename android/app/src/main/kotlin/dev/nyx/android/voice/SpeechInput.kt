package dev.nyx.android.voice

import kotlinx.coroutines.flow.StateFlow

data class SpeechState(
    val phase: Phase = Phase.Starting,
    /** All that was heard, also what may still change. */
    val text: String = "",
    /** How loud it was at the last few moments, from 0 to 1, the newest last. */
    val levels: List<Float> = emptyList(),
    /** Why it stopped although nobody asked it to. */
    val why: Why? = null,
) {
    enum class Phase {
        Starting,
        Listening,

        /** It was told to stop, and the last words are still being understood. */
        Ending,

        /** It stopped, and [SpeechState.text] is final. */
        Heard,
        NothingHeard,
        Failed,

        /** The phone has no speech recognition. */
        Missing,
    }

    enum class Why {
        /** Nobody said anything for a long time. */
        Quiet,

        /** No recogniser of the phone knows the language now. */
        Language,
        Network,

        /** Another app has the recogniser, or it was asked too often. */
        Busy,
        NotAllowed,
        Broken,
    }

    val isOpen: Boolean get() = phase == Phase.Starting || phase == Phase.Listening || phase == Phase.Ending

    fun louder(level: Float) = copy(levels = (levels + level.coerceIn(0f, 1f)).takeLast(BARS))

    companion object {
        /** How many moments the picture of the voice shows. */
        const val BARS = 28
    }
}

/** Listens and writes down what is said, until it is told to stop. */
interface SpeechInput {
    val state: StateFlow<SpeechState>

    /** Listens in [language], a BCP 47 tag. What was heard before is gone, unless it is to [keep] it and go on. */
    fun start(language: String, keep: Boolean = false)

    /** The person is done. The last words are waited for, but not for long. */
    fun finish()

    /** Lets go of the microphone at once. What was heard stays in [state]. */
    fun stop()
}
