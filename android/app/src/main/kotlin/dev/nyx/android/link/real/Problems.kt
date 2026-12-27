package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.words.Words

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
internal fun Words.beside(error: CoreError): String? = when (error.kind) {
    CoreError.WRONG_CODE, CoreError.PAIRING_NOT_OPEN, CoreError.NOT_ANSWERING, CoreError.VERSION, CoreError.BUSY -> null
    else -> text(R.string.link_no_pairing, why(error))
}

/** [what] is what the user wanted, as in "open a tab". */
internal fun Words.couldNot(what: String, error: CoreError): String = text(R.string.link_could_not, what, why(error))

/** No answer came, which says nothing of what the Mac did with a request that was on its way. */
internal val CoreError.leavesOpen: Boolean get() = kind == CoreError.CLOSED || kind == CoreError.TIMED_OUT || kind == CoreError.NOT_ANSWERING

/** The Mac put a text into the prompt of an agent, and says no because it did not get further. */
internal val CoreError.inPrompt: Boolean get() = kind == CoreError.REFUSED && "in the prompt of the agent" in text.orEmpty()

/** What is said of an answer to an agent that got no word back. [why] alone would sound as if it had not arrived. */
internal fun Words.answerMayBeThere(why: String): String = "$why ${text(R.string.agent_answer_may_be_there)}"

/** The same of anything else that somebody did. */
internal fun Words.mayBeDone(why: String): String = "$why ${text(R.string.link_may_be_done)}"

/** What is said of something that somebody did and that came to this [error]. */
internal fun Words.told(error: Throwable): String {
    val why = error.message.orEmpty()
    return if ((error as? NotDone)?.unsure == true) mayBeDone(why) else why
}

/** Why, as the end of a sentence without its full stop. */
internal fun Words.why(error: CoreError): String = when (error.kind) {
    CoreError.NOT_ANSWERING -> text(R.string.why_not_answering)
    CoreError.VERSION -> text(R.string.why_version)
    CoreError.BUSY -> text(R.string.why_busy)
    CoreError.TIMED_OUT -> text(R.string.why_timed_out)
    CoreError.CLOSED -> text(R.string.why_closed)
    CoreError.UNPAIRED -> text(R.string.why_unpaired)
    else -> error.text?.trim()?.trimEnd('.')?.takeIf { it.isNotEmpty() } ?: text(R.string.why_unknown)
}

/** What the Mac says begins small and has no full stop. */
internal fun Words.sentence(told: String): String {
    val whole = told.trim().trimEnd('.').replaceFirstChar { it.uppercase() }
    return if (whole.isEmpty()) text(R.string.link_wrong) else "$whole."
}
