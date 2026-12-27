package dev.nyx.android.terminal

import dev.nyx.android.settings.PaneText
import kotlin.math.floor

// How large the text of a pane is that keeps the size it has on the Mac. Pure functions.

/** The smallest text that can still be made out. A pane that is too wide even then goes on past the edge. */
const val FLOOR_SIZE = 7f

/** With how the phone is held, unless the person chose for this pane. */
fun widthOf(chosen: PaneText?, landscape: Boolean): PaneText =
    chosen ?: PaneText(if (landscape) PaneText.Mode.Fit else PaneText.Mode.Readable)

/** The other one of the two modes. From a size of its own, the whole width comes first. */
fun PaneText.other(): PaneText =
    PaneText(if (mode == PaneText.Mode.Fit) PaneText.Mode.Readable else PaneText.Mode.Fit)

/** The size in sp for a pane. [readable] is the one of the settings, [fitting] the one all columns fit with. */
fun PaneText.sizeWith(readable: Float, fitting: Float): Float = when (mode) {
    PaneText.Mode.Readable -> readable
    PaneText.Mode.Fit -> fitting
    PaneText.Mode.Free -> size ?: readable
}

/**
 * The largest size with which [cols] columns fit on [room] pixels, never above [readable] and never below the
 * floor. [advance] is how wide a cell is for each pixel of the size of the text, and [toSp] turns such pixels into
 * the sp of a phone, whose large fonts need not grow evenly.
 */
fun fittingSize(cols: Int, room: Float, advance: Float, readable: Float, toSp: (Float) -> Float = { it }): Float {
    if (cols <= 0 || room <= 0f || advance <= 0f) return readable
    // Twentieths, rounded down: a column must not be cut for a hundredth of a pixel.
    val size = floor(toSp(room / (cols * advance)) * 20f + 0.001f) / 20f
    return size.coerceAtMost(readable).coerceAtLeast(minOf(FLOOR_SIZE, readable))
}

/** Notices two quick taps with two fingers. */
class TwoFingerTaps {
    private var last = Long.MIN_VALUE / 2

    /** Two fingers were on the screen from [from] to [to], in milliseconds. [still] means they did not move apart. */
    fun ended(from: Long, to: Long, still: Boolean): Boolean {
        val tap = still && to - from <= TAP_MS
        val second = tap && from - last <= BETWEEN_MS
        last = if (tap && !second) to else Long.MIN_VALUE / 2
        return second
    }

    private companion object {
        const val TAP_MS = 250L
        const val BETWEEN_MS = 350L
    }
}
