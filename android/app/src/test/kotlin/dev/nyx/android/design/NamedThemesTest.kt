package dev.nyx.android.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import dev.nyx.android.settings.TerminalColours
import dev.nyx.android.settings.ThemeChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class NamedThemesTest {
    private val themes = ThemeChoice.entries.mapNotNull { choice -> choice.named?.let { choice to it } }

    /** As WCAG 2 counts it, from 1 to 21. */
    private fun contrast(a: Color, b: Color): Float {
        val (dark, light) = listOf(a.luminance(), b.luminance()).sorted()
        return (light + 0.05f) / (dark + 0.05f)
    }

    private fun check(least: Float, pairs: (NyxPalette) -> Map<String, Pair<Color, Color>>) {
        val poor = themes.flatMap { (choice, palette) ->
            pairs(palette).mapValues { contrast(it.value.first, it.value.second) }.filterValues { it < least }.map { "$choice, ${it.key}: ${it.value}" }
        }
        assertEquals(emptyList<String>(), poor)
    }

    @Test
    fun `contrast is counted as it should be`() {
        assertEquals(21f, contrast(Color.White, Color.Black), 0.01f)
        assertEquals(4.54f, contrast(Color(0xFF767676), Color.White), 0.01f)
    }

    @Test
    fun `there are four`() = assertEquals(
        listOf(ThemeChoice.LastWash to true, ThemeChoice.Radar to true, ThemeChoice.Aisle to false, ThemeChoice.Clothesline to false),
        themes.map { (choice, palette) -> choice to palette.colors.isDark },
    )

    @Test
    fun `text reads well`() = check(7f) {
        with(it.colors) { mapOf("ink on background" to (ink to background), "ink on card" to (ink to card)) }
    }

    @Test
    fun `quiet text and the accent can be read`() = check(4.5f) {
        with(it.colors) {
            mapOf(
                "muted on background" to (muted to background),
                "muted on card" to (muted to card),
                "onAccent on accent" to (onAccent to accent),
                "onTint on tint" to (onTint to tint),
                "accent on card" to (accent to card),
            )
        }
    }

    @Test
    fun `the states can be read on a card and on their own ground`() = check(4.5f) {
        with(it.colors) {
            mapOf(
                "good on card" to (good to card),
                "good on goodSoft" to (good to goodSoft),
                "busy on card" to (busy to card),
                "busy on busySoft" to (busy to busySoft),
                "running on card" to (running to card),
                "running on runningSoft" to (running to runningSoft),
                "bad on card" to (bad to card),
                "bad on badSoft" to (bad to badSoft),
            )
        }
    }

    /** The first is black, which programs use as a ground. */
    @Test
    fun `the colours of a terminal can be read in it`() = check(4.5f) { palette ->
        with(palette.terminal) { ansi.withIndex().drop(1).associate { (index, color) -> "colour $index" to (color to background) } }
    }

    @Test
    fun `a terminal is as dark as its theme`() {
        for ((_, palette) in themes) assertEquals(palette.colors.isDark, palette.terminal.isDark)
    }

    @Test
    fun `a terminal has the colours of the theme when they are of the kind that was chosen`() {
        for ((choice, palette) in themes) {
            val own = palette.terminal
            assertSame("$choice", own, TerminalColours.FollowTheme.of(own))
            assertSame("$choice", if (own.isDark) own else TerminalColors.Dark, TerminalColours.Dark.of(own))
            assertSame("$choice", if (own.isDark) TerminalColors.Light else own, TerminalColours.Light.of(own))
        }
    }

    @Test
    fun `only the first choice follows the phone`() {
        for (choice in ThemeChoice.entries) {
            val (light, dark) = choice.palette(phoneIsDark = false) to choice.palette(phoneIsDark = true)
            if (choice == ThemeChoice.System) {
                assertSame(NyxPalette.Light, light)
                assertSame(NyxPalette.Dark, dark)
            } else {
                assertSame("$choice", light, dark)
            }
        }
        assertTrue(ThemeChoice.Dark.palette(false).colors.isDark)
    }
}
