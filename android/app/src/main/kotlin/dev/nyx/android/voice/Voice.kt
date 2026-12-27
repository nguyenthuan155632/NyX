package dev.nyx.android.voice

import androidx.compose.runtime.staticCompositionLocalOf
import java.util.Locale

/** Typing by voice, wherever a text can be spoken. [language] is the one chosen in the settings just now. */
class Voice(val speech: SpeechInput, val language: () -> Locale) {
    /** With [keep] it goes on behind what was heard before. */
    fun speak(keep: Boolean = false) = speech.start(language().toLanguageTag(), keep)
}

val LocalVoice = staticCompositionLocalOf<Voice> { error("no voice here") }

/** "English (US)". */
fun languageName(locale: Locale): String {
    val language = locale.getDisplayLanguage(Locale.ENGLISH)
    return if (locale.country.isEmpty()) language else "$language (${locale.country})"
}

/** The language of a setting: null follows the phone. */
fun spokenLanguage(tag: String?): Locale = if (tag == null) Locale.getDefault() else Locale.forLanguageTag(tag)
