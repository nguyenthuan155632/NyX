package dev.nyx.android.agent.voice

import androidx.annotation.StringRes
import kotlinx.coroutines.flow.StateFlow

/** Hears a reply. Everything about recognition stays behind this. */
interface VoiceSource {
    /** The language it listens in, as the person reads it: "English (US)". */
    val language: String

    /** The user has to allow the microphone before [start]. */
    val needsMicrophone: Boolean

    val listening: StateFlow<Boolean>

    /** Why it does not listen although nobody stopped it, such as that nothing was heard. */
    @get:StringRes
    val problem: StateFlow<Int?>

    /** Everything heard since [start], growing and corrected as it goes. */
    val transcript: StateFlow<String>

    /** How loud it is right now, from 0 to 1. */
    val level: StateFlow<Float>

    /** Begins with an empty transcript. */
    fun start()

    /** The transcript stays until the next [start]. */
    fun stop()
}
