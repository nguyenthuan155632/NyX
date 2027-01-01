package dev.nyx.android.design

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

private val LocalPalette = staticCompositionLocalOf { NyxPalette.Light }

object Nyx {
    val colors: NyxColors
        @Composable @ReadOnlyComposable get() = LocalPalette.current.colors

    /** The colours of a terminal that follows the theme, and of code. */
    val terminal: TerminalColors
        @Composable @ReadOnlyComposable get() = LocalPalette.current.terminal
}

@Composable
fun NyxTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) = NyxTheme(NyxPalette.of(dark), content)

@Composable
fun NyxTheme(palette: NyxPalette, content: @Composable () -> Unit) {
    val colors = palette.colors
    MaterialTheme(colorScheme = materialColors(colors), typography = MaterialType) {
        CompositionLocalProvider(
            LocalPalette provides palette,
            LocalContentColor provides colors.ink,
            LocalTextStyle provides NyxType.message,
            LocalTextSelectionColors provides TextSelectionColors(colors.accent, colors.accent.copy(alpha = 0.3f)),
            content = content,
        )
    }
}

/** Material is only used for behaviour (sheets, ripples). Its colours are mapped so none of its own show. */
private fun materialColors(c: NyxColors): ColorScheme {
    val base = if (c.isDark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = c.accent,
        onPrimary = c.onAccent,
        primaryContainer = c.tint,
        onPrimaryContainer = c.onTint,
        secondary = c.onTint,
        onSecondary = c.tint,
        secondaryContainer = c.tint,
        onSecondaryContainer = c.onTint,
        tertiary = c.running,
        background = c.background,
        onBackground = c.ink,
        surface = c.background,
        onSurface = c.ink,
        surfaceVariant = c.sunken,
        onSurfaceVariant = c.muted,
        surfaceTint = Color.Transparent,
        surfaceContainerLowest = c.background,
        surfaceContainerLow = c.background,
        surfaceContainer = c.card,
        surfaceContainerHigh = c.card,
        surfaceContainerHighest = c.sunken,
        outline = c.muted,
        outlineVariant = c.line,
        error = c.bad,
        onError = c.background,
    )
}

private val MaterialType = Typography(
    bodyLarge = NyxType.message,
    bodyMedium = NyxType.rowText,
    bodySmall = NyxType.small,
    labelLarge = NyxType.button,
    labelMedium = NyxType.destination,
    titleLarge = NyxType.question,
    titleMedium = NyxType.cardTitle,
    headlineMedium = NyxType.headline,
)
