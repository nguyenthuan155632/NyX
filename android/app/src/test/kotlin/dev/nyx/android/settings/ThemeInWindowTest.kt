package dev.nyx.android.settings

import android.app.Activity
import android.content.Context
import android.util.TypedValue
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.core.view.WindowCompat
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** What the system draws around the app, and before it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ThemeInWindowTest {
    @get:Rule
    val compose = createEmptyComposeRule()

    private val app = ApplicationProvider.getApplicationContext<NyxApplication>()

    private val Activity.hasDarkIcons
        get() = WindowCompat.getInsetsController(window, window.decorView).let {
            assertEquals(it.isAppearanceLightStatusBars, it.isAppearanceLightNavigationBars)
            it.isAppearanceLightStatusBars
        }

    private fun darkIcons(theme: ThemeChoice): Boolean {
        app.container.settings.chooseTheme(theme)
        var dark = false
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            compose.waitForIdle()
            scenario.onActivity { dark = it.hasDarkIcons }
        }
        return dark
    }

    private fun check(phoneIsDark: Boolean) {
        for (theme in ThemeChoice.entries) {
            assertEquals("$theme", !theme.palette(phoneIsDark).colors.isDark, darkIcons(theme))
        }
    }

    @Test
    @Config(qualifiers = "notnight")
    fun `the icons of the system follow the theme on a light phone`() = check(phoneIsDark = false)

    @Test
    @Config(qualifiers = "night")
    fun `the icons of the system follow the theme on a dark phone`() = check(phoneIsDark = true)

    @Test
    fun `the app starts on the background of its theme`() {
        for (phone in listOf("notnight", "night")) {
            RuntimeEnvironment.setQualifiers(phone)
            for (theme in ThemeChoice.entries - ThemeChoice.System) {
                assertEquals("$theme", theme.palette(false).colors.background.toArgb(), app.windowBackground(theme.startStyle))
            }
            val standard = ThemeChoice.System.palette(phone == "night").colors.background
            assertEquals(standard.toArgb(), app.windowBackground(app.applicationInfo.theme))
        }
        assertEquals(0, ThemeChoice.System.startStyle)
    }

    private fun Context.windowBackground(style: Int): Int {
        val theme = resources.newTheme().apply { applyStyle(style, true) }
        return TypedValue().also { theme.resolveAttribute(android.R.attr.windowBackground, it, true) }.data
    }
}
