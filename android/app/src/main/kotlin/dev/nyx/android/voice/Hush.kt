package dev.nyx.android.voice

import android.content.Context
import android.media.AudioManager
import androidx.core.content.edit
import androidx.core.content.getSystemService

/**
 * Keeps a recogniser from sounding each time it is started again: some play their sound where music plays. That is
 * silenced for that moment, and only while nothing plays. It is noted down first, so that the next start of the app
 * undoes it when this one ends in between.
 */
internal class Hush(context: Context) {
    private val audio = context.getSystemService<AudioManager>()
    private val notes = context.getSharedPreferences("hush", Context.MODE_PRIVATE)
    private var on = false

    init {
        if (notes.getBoolean(MUTED, false)) loud()
    }

    fun quiet() {
        val audio = audio ?: return
        if (on || audio.isMusicActive || audio.isStreamMute(AudioManager.STREAM_MUSIC)) return
        notes.edit(commit = true) { putBoolean(MUTED, true) }
        on = true
        change(AudioManager.ADJUST_MUTE)
    }

    fun over() {
        if (on) loud()
    }

    private fun loud() {
        on = false
        change(AudioManager.ADJUST_UNMUTE)
        notes.edit(commit = true) { remove(MUTED) }
    }

    private fun change(how: Int) {
        try {
            audio?.adjustStreamVolume(AudioManager.STREAM_MUSIC, how, 0)
        } catch (_: SecurityException) {
            // Not while the phone lets nobody disturb. It makes no sound then either.
        }
    }

    private companion object {
        const val MUTED = "muted"
    }
}
