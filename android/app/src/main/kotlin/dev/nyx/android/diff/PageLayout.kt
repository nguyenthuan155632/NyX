package dev.nyx.android.diff

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.LowBelow
import dev.nyx.android.design.RailWidth
import dev.nyx.android.design.WideFrom

/** How a list and what is opened from it share the screen. */
enum class PageLayout {
    /** One at a time. */
    One,

    /** Beside each other on a phone that lies on its side, where every line of height counts. */
    Low,

    /** Beside each other with room to spare. */
    Roomy,
    ;

    /** What the list takes of [width]. */
    fun listWidth(width: Dp): Dp = when (this) {
        One -> width
        Low -> (width * 0.4f).coerceAtMost(330.dp)
        Roomy -> (width * 0.42f).coerceAtMost(400.dp)
    }.coerceAtLeast(240.dp)
}

/** For a page of this size, which has the rail beside it on a wide screen. */
fun pageLayout(width: Dp, height: Dp): PageLayout = when {
    width < WideFrom - RailWidth -> PageLayout.One
    height < LowBelow -> PageLayout.Low
    else -> PageLayout.Roomy
}
