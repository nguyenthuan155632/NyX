package dev.nyx.android.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.DeviceConfigurationOverride
import androidx.compose.ui.test.FontScale
import androidx.compose.ui.test.WindowInsets
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.then
import androidx.core.graphics.Insets
import androidx.core.view.WindowInsetsCompat
import com.github.takahirom.roborazzi.ExperimentalRoborazziApi
import com.github.takahirom.roborazzi.captureScreenRoboImage
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.settings.ThemeChoice

/** The frame of the design: 412 x 892 dp, drawn at two pixels per dp. */
const val PHONE = "w412dp-h892dp-xhdpi"
const val PHONE_LANDSCAPE = "w892dp-h412dp-land-xhdpi"
const val FOLDABLE = "w904dp-h840dp-land-xhdpi"
const val LARGE_TABLET = "w1280dp-h800dp-land-xhdpi"
const val TABLET = "w1024dp-h768dp-land-xhdpi"

/** Where the pictures go, from the folder of the module. */
internal const val FOLDER = "build/outputs/roborazzi"

/** The themes with a name, as the names of their pictures end. */
val Named: Map<String, NyxPalette> = ThemeChoice.entries.mapNotNull { choice -> choice.named?.let { fileName(choice) to it } }.toMap()

/** All that can be drawn. */
val Palettes: Map<String, NyxPalette> = mapOf("light" to NyxPalette.Light, "dark" to NyxPalette.Dark) + Named

/** "last-wash" for LastWash. */
fun fileName(theme: ThemeChoice): String = theme.name.replace(Regex("(?<=[a-z])(?=[A-Z])"), "-").lowercase()

/** The bars the design leaves room for: 24 dp of gesture bar, and a [status] bar that differs by device. All in dp. */
private fun systemBars(status: Int, keyboard: Int) = WindowInsetsCompat.Builder()
    .setInsets(WindowInsetsCompat.Type.statusBars(), Insets.of(0, status * 2, 0, 0))
    .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, 24 * 2))
    .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, keyboard * 2))
    .setVisible(WindowInsetsCompat.Type.ime(), keyboard > 0)
    .build()

fun ComposeContentTestRule.show(
    dark: Boolean,
    fontScale: Float = 1f,
    status: Int = 36,
    keyboard: Int = 0,
    content: @Composable () -> Unit,
) = show(NyxPalette.of(dark), fontScale, status, keyboard, content)

fun ComposeContentTestRule.show(
    palette: NyxPalette,
    fontScale: Float = 1f,
    status: Int = 36,
    keyboard: Int = 0,
    content: @Composable () -> Unit,
) {
    mainClock.autoAdvance = false
    setContent {
        DeviceConfigurationOverride(
            DeviceConfigurationOverride.WindowInsets(systemBars(status, keyboard)) then
                DeviceConfigurationOverride.FontScale(fontScale),
        ) {
            // The ground that the app paints under every page.
            NyxTheme(palette) { Box(Modifier.fillMaxSize().background(Nyx.colors.background)) { content() } }
        }
    }
    mainClock.advanceTimeByFrame()
}

/** The whole screen, with the sheets over it, which are windows of their own. */
@OptIn(ExperimentalRoborazziApi::class)
fun capture(name: String) = captureScreenRoboImage("$FOLDER/$name.png")
