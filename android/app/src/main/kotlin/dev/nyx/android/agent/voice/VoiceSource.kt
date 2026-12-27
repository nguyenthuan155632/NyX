package dev.nyx.android.agent.voice

import kotlinx.coroutines.flow.StateFlow

/** Hears a reply. Asking for the microphone and everything about recognition stays behind this. */
interface VoiceSource {
    /** The language it listens in, as the person reads it: "English (US)". */
    val language: String

    val listening: StateFlow<Boolean>

    /** Everything heard since [start], growing and corrected as it goes. */
    val transcript: StateFlow<String>

    /** How loud it is right now, from 0 to 1. */
    val level: StateFlow<Float>

    /** Begins with an empty transcript. */
    fun start()

    /** The transcript stays until the next [start]. */
    fun stop()
}
