package dev.nyx.android.settings

import android.app.Activity
import android.os.Build
import androidx.annotation.StyleRes
import dev.nyx.android.R

/** What the system draws in while the app starts. It knows only the setting of the phone, unless it has a style to use. 0 is for none. */
internal val ThemeChoice.startStyle: Int
    @StyleRes get() = when (this) {
        ThemeChoice.System -> 0
        ThemeChoice.Light -> R.style.Theme_Nyx_Start_Light
        ThemeChoice.Dark -> R.style.Theme_Nyx_Start_Dark
        ThemeChoice.LastWash -> R.style.Theme_Nyx_Start_LastWash
        ThemeChoice.Radar -> R.style.Theme_Nyx_Start_Radar
        ThemeChoice.Aisle -> R.style.Theme_Nyx_Start_Aisle
        ThemeChoice.Clothesline -> R.style.Theme_Nyx_Start_Clothesline
        ThemeChoice.Foil -> R.style.Theme_Nyx_Start_Foil
        ThemeChoice.Mac -> R.style.Theme_Nyx_Start_Mac
        ThemeChoice.TwoInks -> R.style.Theme_Nyx_Start_TwoInks
        ThemeChoice.Teams -> R.style.Theme_Nyx_Start_Teams
        ThemeChoice.LowWater -> R.style.Theme_Nyx_Start_LowWater
        ThemeChoice.Candle -> R.style.Theme_Nyx_Start_Candle
        ThemeChoice.Thaw -> R.style.Theme_Nyx_Start_Thaw
        ThemeChoice.Shift -> R.style.Theme_Nyx_Start_Shift
    }

/** From the next start on. The system keeps it. Before Android 12 there is no way to tell it. */
fun Activity.startIn(theme: ThemeChoice) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) splashScreen.setSplashScreenTheme(theme.startStyle)
}
