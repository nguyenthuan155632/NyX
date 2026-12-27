package dev.nyx.android.words

import android.app.Application
import android.content.Context
import android.content.res.Configuration
import android.text.format.DateFormat
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.MainActivity
import dev.nyx.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.util.Locale

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "vi-rVN-night")
class InEnglishTest {
    private fun Context.oneFile() = resources.getQuantityString(R.plurals.changes_commit_files, 1, 1)

    @Test
    fun `one is one on a phone in Vietnamese`() {
        assertEquals("Commit 1 file", ApplicationProvider.getApplicationContext<Application>().inEnglish().oneFile())
        assertEquals("Commit 1 file", Robolectric.buildActivity(MainActivity::class.java).get().oneFile())
    }

    @Test
    fun `the rest follows the phone`() {
        RuntimeEnvironment.setFontScale(1.3f)
        val app = ApplicationProvider.getApplicationContext<Application>().inEnglish()
        assertEquals(1.3f, app.resources.configuration.fontScale)
        assertEquals(Configuration.UI_MODE_NIGHT_YES, app.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK)
        assertEquals("vi", Locale.getDefault().language)
        assertTrue("as is the custom there", DateFormat.is24HourFormat(app.inPhoneLanguage()))
    }
}
