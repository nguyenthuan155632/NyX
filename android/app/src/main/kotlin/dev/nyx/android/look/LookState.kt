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
    /** What was done to the page, or asked for, and did not work. */
    val notDone: String? = null,
    /** A text that did not get into the page. It goes back into the field. */
    val untyped: String? = null,
    /** What came of asking for a picture just now. */
    val check: Check? = null,
)

/** Somebody asked for a picture now, and sees that it was heard. */
sealed interface Check {
    data object Asking : Check

    /** It looks as before. */
    data class Same(val at: Long) : Check
    data class Changed(val at: Long) : Check

    /** [why] is in the words of the Mac. Null: it did not answer in time. */
    data class Failed(val at: Long, val why: String?) : Check
}

/** How old the picture is, or for how long it has been the same. */
fun LookState.line(now: Long, words: Words): String {
    checkLine(now, words)?.let { return it }
    if (paused) return words.text(R.string.look_paused_short)
    val at = at ?: return words.text(if (refused != null || lost) R.string.look_nothing else R.string.look_first)
    val seconds = seconds(at, now)
    if (seconds == 0) return words.text(R.string.look_updated_now)
    val ago = span(seconds, words)
    // The Mac sends nothing while it looks the same, so an old picture of something that is watched is right.
    val same = live && !lost && refused == null && seconds >= SAME_AFTER
    return words.text(if (same) R.string.look_same else R.string.look_updated, ago)
}

/** What the last tap on refresh came to, for as long as that is news. Null: the line is about the picture. */
private fun LookState.checkLine(now: Long, words: Words): String? = when (check) {
    null -> null
    Check.Asking -> words.text(R.string.look_checking)
    is Check.Changed -> if (seconds(check.at, now) < NEWS) words.text(R.string.look_updated_now) else null
    is Check.Failed -> if (seconds(check.at, now) < NEWS) words.text(R.string.look_check_failed) else null
    is Check.Same -> when {
        seconds(check.at, now) < NEWS -> words.text(R.string.look_checked_now)
        // Else nothing says that the picture is still right.
        !live && !paused && !lost && refused == null -> words.text(R.string.look_checked, span(seconds(check.at, now), words))
        else -> null
    }
}

private fun seconds(from: Long, now: Long) = ((now - from) / 1000).coerceAtLeast(0).toInt()

private fun span(seconds: Int, words: Words) = when {
    seconds < 60 -> words.text(R.string.look_seconds, seconds)
    seconds < 3600 -> words.text(R.string.time_minutes, seconds / 60)
    else -> words.text(R.string.time_hours, seconds / 3600)
}

private const val SAME_AFTER = 15

/** For how many seconds the line says what came of a tap on refresh. */
private const val NEWS = 10
