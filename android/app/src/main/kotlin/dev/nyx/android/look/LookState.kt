package dev.nyx.android.look

import androidx.compose.ui.graphics.ImageBitmap
import dev.nyx.android.R
import dev.nyx.android.link.PictureData
import dev.nyx.android.words.Words

/** What was seen last of a target, and how that goes on. Times are in milliseconds, by the clock of the phone. */
data class LookState(
    val picture: ImageBitmap? = null,
    /** The file of [picture], to keep or to share. */
    val file: PictureData? = null,
    /** When it came. */
    val at: Long? = null,
    /** A newer one is awaited. */
    val loading: Boolean = true,
    /** Pictures come by themselves when it looks different. */
    val live: Boolean = false,
    /** Why there is no picture now, in the words of the Mac. */
    val refused: String? = null,
    /** The Mac cannot be reached. */
    val lost: Boolean = false,
    /** Nobody touched it for long. */
    val paused: Boolean = false,
    /** What was done to the page and did not work. */
    val notDone: String? = null,
)

/** How old the picture is, or for how long it has been the same. */
fun LookState.line(now: Long, words: Words): String {
    if (paused) return words.text(R.string.look_paused_short)
    val at = at ?: return words.text(if (refused != null || lost) R.string.look_nothing else R.string.look_first)
    val seconds = ((now - at) / 1000).coerceAtLeast(0).toInt()
    val ago = when {
        seconds < 60 -> words.text(R.string.look_seconds, seconds)
        seconds < 3600 -> words.text(R.string.time_minutes, seconds / 60)
        else -> words.text(R.string.time_hours, seconds / 3600)
    }
    // The Mac sends nothing while it looks the same, so an old picture of something that is watched is right.
    val same = live && !lost && refused == null && seconds >= SAME_AFTER
    return words.text(if (same) R.string.look_same else R.string.look_updated, ago)
}

private const val SAME_AFTER = 15
