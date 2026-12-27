package dev.nyx.android.words

import android.content.Context
import androidx.test.core.app.ApplicationProvider

/** The words of the app as the tests read them: in English. Needs the Robolectric runner. */
fun phoneWords(): Words = ResourceWords(ApplicationProvider.getApplicationContext<Context>().resources)
