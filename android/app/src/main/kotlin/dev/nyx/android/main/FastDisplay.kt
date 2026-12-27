package dev.nyx.android.main

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Display
import android.view.Window

/**
 * Has the display run at its highest rate from the first touch until what it set in motion has come to rest. Android
 * offers an app less than that unless it asks. Who goes on asking keeps some phones at that rate while nothing moves.
 * [ask] is told what to ask for, on the main thread.
 */
class FastDisplay(private val ask: (fast: Boolean) -> Unit) {
    private val later = Handler(Looper.getMainLooper())
    private var touched = 0L
    private var asks = false

    /** Whether the person wants it at all. */
    var isOn = false
        set(on) {
            field = on
            if (!on) rest()
        }

    /** To be called for every touch. */
    fun touched() {
        touched = SystemClock.uptimeMillis()
        if (!isOn || asks) return
        asks = true
        ask(true)
        later.postDelayed(::restWhenStill, STILL_MS)
    }

    private fun restWhenStill() {
        if (!asks) return
        val left = touched + STILL_MS - SystemClock.uptimeMillis()
        if (left > 0) later.postDelayed(::restWhenStill, left) else rest()
    }

    private fun rest() {
        later.removeCallbacksAndMessages(null)
        if (asks) ask(false)
        asks = false
    }

    private companion object {
        /** A list that was thrown as hard as one can has stopped by then. */
        const val STILL_MS = 4_000L
    }
}

/** Asks for the highest rate of the display while this window is in front, or for nothing. */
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
