package dev.nyx.android.design

import androidx.compose.runtime.Immutable

/** A theme: the colours of the app, and those of a terminal that follows it. The named ones are in `design/themes`. */
@Immutable
class NyxPalette(val colors: NyxColors, val terminal: TerminalColors) {
    companion object {
        val Light = NyxPalette(LightColors, TerminalColors.Light)
        val Dark = NyxPalette(DarkColors, TerminalColors.Dark)

        /** The theme without a name, as the phone has it. */
        fun of(dark: Boolean): NyxPalette = if (dark) Dark else Light
    }
}
