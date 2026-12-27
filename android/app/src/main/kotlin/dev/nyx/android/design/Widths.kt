package dev.nyx.android.design

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import androidx.window.core.layout.WindowSizeClass
import androidx.window.core.layout.WindowSizeClass.Companion.BREAKPOINTS_V2
import androidx.window.core.layout.computeWindowSizeClass

/** From this width on, tab cards stand in two columns and the destinations in a rail at the side. */
val WideFrom = WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND.dp

/** Below this height a phone lies on its side. */
val LowBelow = WindowSizeClass.HEIGHT_DP_MEDIUM_LOWER_BOUND.dp

/** What the rail takes of it. */
val RailWidth = 88.dp

/** The same on a phone on its side, which has less to give. */
val LowRailWidth = 84.dp

/** The arrangements the design has, by the size class of the window. */
enum class WindowShape {
    /** Upright: one column, the destinations in a bar at the bottom. */
    Phone,

    /** A phone on its side: a rail, what waits at the left and the tabs at the right. */
    Low,

    /** Between a phone and a foldable: a rail, and the tabs in two columns. */
    Medium,

    /** An open foldable or a small tablet: the tabs, and one pane beside them. */
    TwoPane,

    /** A large tablet: a rail, the tabs, and all the panes of a tab in their places. */
    Large,
    ;

    /** Whether the destinations stand in a rail at the side. */
    val hasRail: Boolean get() = this == Low || this == Medium || this == Large

    companion object {
        fun of(widthDp: Float, heightDp: Float): WindowShape {
            val size = BREAKPOINTS_V2.computeWindowSizeClass(widthDp, heightDp)
            return when {
                !size.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND) -> Phone
                !size.isHeightAtLeastBreakpoint(WindowSizeClass.HEIGHT_DP_MEDIUM_LOWER_BOUND) -> Low
                size.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_LARGE_LOWER_BOUND) -> Large
                size.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND) -> TwoPane
                else -> Medium
            }
        }
    }
}

/** The shape of the window the app has now. It changes when the phone turns, unfolds or shares its screen. */
@Composable
fun windowShape(): WindowShape {
    val size = LocalWindowInfo.current.containerSize
    return with(LocalDensity.current) { WindowShape.of(size.width.toDp().value, size.height.toDp().value) }
}
