package dev.nyx.android.settings

import dev.nyx.android.R
import dev.nyx.android.words.Words
import java.util.Locale

/** The language spoken when typing by voice, against what the recogniser offers. */
data class VoiceStatus(
    val tag: String,
    val line: String,
    /** The recogniser does not have the language yet. */
    val missing: Boolean = false,
    val downloading: Boolean = false,
) {
    /** English can take the place of the language that is missing. */
    val canBeEnglish: Boolean get() = !sameLanguage(tag, "en")
}

/** [phone] is the language of the phone, which counts while nothing is chosen. */
fun voiceStatus(chosen: String?, phone: String, offer: VoiceOffer?, words: Words): VoiceStatus {
    val tag = chosen ?: phone
    val name = languageName(tag)
    // Nothing is missing while the recogniser has not said what it has.
    if (offer == null || (offer.ready.isEmpty() && offer.downloadable.isEmpty() && offer.downloading.isEmpty())) {
        return VoiceStatus(tag, name)
    }
    if (offer.ready.any { sameLanguage(it, tag) }) return VoiceStatus(tag, name)
    val downloading = offer.downloading.any { sameLanguage(it, tag) }
    val language = Locale.forLanguageTag(tag).getDisplayLanguage(Locale.ENGLISH)
    return VoiceStatus(tag, words.text(R.string.settings_voice_missing_named, language), missing = true, downloading = downloading)
}

/** The tag to download so that [tag] can be spoken. */
fun downloadTag(tag: String, offer: VoiceOffer?): String {
    val tags = offer?.downloadable.orEmpty()
    return tags.find { it.equals(tag, ignoreCase = true) } ?: tags.find { sameLanguage(it, tag) } ?: tag
}

/** The English to fall back to: American where there is a choice. */
fun englishTag(offer: VoiceOffer?): String {
    val ready = offer?.ready.orEmpty()
    return ready.find { it.equals("en-US", ignoreCase = true) } ?: ready.find { sameLanguage(it, "en") } ?: "en-US"
}

/** A recogniser that knows English for one country is good enough for the English of another. */
private fun sameLanguage(one: String, other: String): Boolean =
    Locale.forLanguageTag(one).language == Locale.forLanguageTag(other).language

/** "English (US)", "Japanese (Japan)", "Esperanto". */
fun languageName(tag: String): String {
    val locale = Locale.forLanguageTag(tag)
    val language = locale.getDisplayLanguage(Locale.ENGLISH).ifEmpty { tag }
    val place = when (locale.country) {
        "" -> locale.getDisplayScript(Locale.ENGLISH)
        "US" -> "US"
        "GB" -> "UK"
        else -> locale.getDisplayCountry(Locale.ENGLISH)
    }
    return if (place.isEmpty()) language else "$language ($place)"
}

/** The tags whose names contain what was typed, sorted by name. */
fun findLanguages(tags: List<String>, typed: String): List<String> = tags
    .filter { languageName(it).contains(typed.trim(), ignoreCase = true) }
    .sortedBy(::languageName)
