package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.TagShape

@Composable
fun ThemeSheet(theme: ThemeChoice, onChoose: (ThemeChoice) -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss) {
    BarsFollowTheme()
    val phoneIsDark = isSystemInDarkTheme()
    Text(stringResource(R.string.settings_theme), Modifier.semantics { heading() }, style = NyxType.question)
    SettingsGroup(null, Modifier.selectableGroup()) {
        for (choice in ThemeChoice.entries) {
            if (choice.ordinal > 0) RowDivider()
            ChoiceRow(
                stringResource(choice.label),
                chosen = choice == theme,
                sample = { Swatches(choice.palette(phoneIsDark).colors) },
            ) { onChoose(choice) }
        }
    }
}

/** The main colours of a theme, side by side. Its name stands beside them, so they are decoration. */
@Composable
private fun Swatches(colors: NyxColors) = Row(Modifier.clip(TagShape).border(1.dp, Nyx.colors.line, TagShape)) {
    val shown = with(colors) { listOf(background, card, ink, accent, good, busy, running, bad) }
    for (color in shown) Box(Modifier.size(12.dp, 24.dp).background(color))
}

/** A sheet is a window of its own, and sets the icons of the system bars only as it opens. Here the theme changes below it. */
@Composable
private fun BarsFollowTheme() {
    val view = LocalView.current
    val dark = Nyx.colors.isDark
    LaunchedEffect(view, dark) {
        val window = (view.parent as? DialogWindowProvider)?.window ?: return@LaunchedEffect
        WindowCompat.getInsetsController(window, view).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
}
