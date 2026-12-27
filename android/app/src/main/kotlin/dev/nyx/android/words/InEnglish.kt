package dev.nyx.android.words

import android.content.Context
import android.content.res.Configuration
import java.util.Locale

/**
 * This context with its texts counted in English, which is the only language they are written in. Android would
 * count them in the language of the phone, and Vietnamese or Japanese has no form for one: "Commit 1 files". All
 * else, such as the size of the text and the theme, still follows the phone, and so does the language that is spoken.
 *
 * Not for the application itself: Android takes the language of the whole process from there.
 */
fun Context.inEnglish(): Context = inLanguage(Locale.US)

/** The way back from [inEnglish], for how the person writes the time: the language says so where they did not. */
fun Context.inPhoneLanguage(): Context = inLanguage(Locale.getDefault())

private fun Context.inLanguage(language: Locale) =
    createConfigurationContext(Configuration().apply { setLocale(language) })
