package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onSizeChanged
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
    // Not the one that is chosen here: that is in view, and the list stays where it is.
    val before = remember { theme }
    Text(stringResource(R.string.settings_theme), Modifier.semantics { heading() }, style = NyxType.question)
    SettingsGroup(null, Modifier.selectableGroup()) {
        for (choice in ThemeChoice.entries) {
            if (choice.ordinal > 0) RowDivider()
            Box(if (choice == before) Modifier.broughtIntoView() else Modifier) {
                ChoiceRow(
                    stringResource(choice.label),
                    chosen = choice == theme,
                    sample = { Swatches(choice.palette(phoneIsDark).colors) },
                ) { onChoose(choice) }
            }
        }
    }
}

/** Once, with the rows above and below it, which say that there is more. */
@Composable
private fun Modifier.broughtIntoView(): Modifier {
    val row = remember { BringIntoViewRequester() }
    var height by remember { mutableIntStateOf(0) }
    val isLaidOut = height > 0
    LaunchedEffect(row, isLaidOut) { if (isLaidOut) row.bringIntoView(Rect(0f, -height.toFloat(), 1f, 2f * height)) }
    return bringIntoViewRequester(row).onSizeChanged { height = it.height }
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
