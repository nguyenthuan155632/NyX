package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp

/** A word on a small coloured plate: the weight of a finding, or what became of it. */
@Composable
fun Tag(text: String, tone: Tone, modifier: Modifier = Modifier) {
    Box(
        modifier.background(tone.fill, TagShape).heightIn(min = 24.dp).padding(horizontal = 9.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, style = NyxType.tag, color = tone.content, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

/** A number on an icon: how many wait there. A [quiet] one only counts. */
@Composable
fun CountBadge(count: Int, modifier: Modifier = Modifier, quiet: Boolean = false) {
    Box(
        modifier
            .sizeIn(minWidth = 18.dp, minHeight = 18.dp)
            .background(if (quiet) Nyx.colors.sunken else Nyx.colors.accent, CircleShape)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) { CappedFontScale { Text(countLabel(count), style = NyxType.badge, color = if (quiet) Nyx.colors.muted else Nyx.colors.onAccent) } }
}

internal fun countLabel(count: Int): String = if (count > 99) "99+" else "$count"

/** For text with a fixed place, which grows with the font size of the phone only as far as it fits. */
@Composable
fun CappedFontScale(max: Float = 1.3f, content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(max)),
        content = content,
    )
}
