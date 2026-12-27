package dev.nyx.android.main

import android.view.Display
import android.view.Window

/**
 * With [fast] the display runs at its highest rate while something moves in this window. Android offers an app less than
 * that unless it asks. It is only a preference: at rest the display goes down by itself, as it does without it.
 */
fun Window.preferFastDisplay(fast: Boolean) {
    @Suppress("DEPRECATION") // The other way to the display is the context of the activity, from API 30 on.
    val display = windowManager.defaultDisplay ?: return
    val mode = if (fast) fastestMode(display.supportedModes.map(::DisplayRate), DisplayRate(display.mode)) else null
    val wanted = mode?.id ?: 0
    if (attributes.preferredDisplayModeId != wanted) attributes = attributes.apply { preferredDisplayModeId = wanted }
}

/** A mode of a display. */
data class DisplayRate(val id: Int, val width: Int, val height: Int, val rate: Float) {
    constructor(mode: Display.Mode) : this(mode.modeId, mode.physicalWidth, mode.physicalHeight, mode.refreshRate)
}

/** The fastest of [modes] with the resolution of [now], or null when none is faster than another. */
fun fastestMode(modes: List<DisplayRate>, now: DisplayRate): DisplayRate? {
    val same = modes.filter { it.width == now.width && it.height == now.height }
    return same.maxByOrNull { it.rate }?.takeIf { best -> same.any { it.rate < best.rate } }
}
