package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState.Reason

/** Which screen says why pairing failed. */
internal fun reason(error: CoreError): Reason = when (error.kind) {
    CoreError.WRONG_CODE -> Reason.WrongCode
    CoreError.PAIRING_NOT_OPEN -> Reason.CodeExpired
    CoreError.VERSION -> Reason.OtherVersion
    // A Mac with too many connections says the same, and waiting helps there too.
    CoreError.BUSY -> Reason.TooManyTries
    else -> Reason.NotAnswering
}

/** What the screen for [reason] leaves out, or null when it says all there is. */
internal fun beside(error: CoreError): String? = when (error.kind) {
    CoreError.WRONG_CODE, CoreError.PAIRING_NOT_OPEN, CoreError.NOT_ANSWERING, CoreError.VERSION, CoreError.BUSY -> null
    else -> "Pairing didn’t work: ${words(error)}."
}

/** [what] is what the user wanted, as in "open a tab". */
internal fun couldNot(what: String, error: CoreError): String = "Couldn’t $what: ${words(error)}."

internal const val NOT_TAILSCALE = "NyX connects through Tailscale. Use your Mac’s Tailscale name."

/** No answer came, which says nothing of what the Mac did with a request that was on its way. */
internal val CoreError.leavesOpen: Boolean get() = kind == CoreError.CLOSED || kind == CoreError.TIMED_OUT || kind == CoreError.NOT_ANSWERING

/** Why, as the end of a sentence without its full stop. */
internal fun words(error: CoreError): String = when (error.kind) {
    CoreError.NOT_ANSWERING -> "the Mac isn’t answering"
    CoreError.VERSION -> "the app and NyX on the Mac have different versions of the remote. Update both"
    CoreError.BUSY -> "the Mac has too many connections. Try again shortly"
    CoreError.TIMED_OUT -> "the Mac didn’t reply in time"
    CoreError.CLOSED -> "the connection was lost"
    CoreError.UNPAIRED -> "the Mac doesn’t know this phone any more"
    else -> error.text?.trim()?.trimEnd('.')?.takeIf { it.isNotEmpty() } ?: "something went wrong"
}
