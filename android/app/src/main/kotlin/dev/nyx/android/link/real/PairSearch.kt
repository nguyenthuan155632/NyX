package dev.nyx.android.link.real

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Where a Mac may be: the addresses of one Mac, the likeliest first. [guess] when it is only known from an
 * earlier pairing, and may be the same Mac as another candidate.
 */
internal data class Candidate(val addrs: List<String>, val guess: Boolean = false)

/**
 * Tries the [candidates] as they come, for [windowMs] at most, until [attempt] gives no error. Gives the
 * error that says most otherwise, or null after a success.
 *
 * There may be several Macs on the network, so one that turns the code down is not the end: others get
 * [graceMs] to be found. But no Mac is tried twice with a wrong code, for three of those use it up.
 */
internal suspend fun searchMac(
    candidates: Flow<Candidate>,
    windowMs: Long,
    graceMs: Long,
    attempt: suspend (List<String>) -> CoreError?,
): CoreError? = coroutineScope {
    val found = Channel<Candidate>(Channel.UNLIMITED)
    val finding = launch {
        withTimeoutOrNull(windowMs) { candidates.collect(found::send) }
        found.close()
    }
    var error = CoreError(CoreError.NOT_ANSWERING)
    val tried = mutableSetOf<String>()
    while (true) {
        val next = if (error.kind == CoreError.NOT_ANSWERING) {
            found.receiveCatching().getOrNull()
        } else {
            withTimeoutOrNull(graceMs) { found.receiveCatching().getOrNull() }
        } ?: break
        if (next.guess && error.kind == CoreError.WRONG_CODE) continue
        val addrs = next.addrs.filter(tried::add)
        if (addrs.isEmpty()) continue
        val failure = attempt(addrs)
        if (failure == null) {
            finding.cancel()
            return@coroutineScope null
        }
        error = moreTelling(error, failure)
    }
    finding.cancel()
    error
}

/** The one of two errors that is of more use to the user; the first when they are equal. */
internal fun moreTelling(a: CoreError, b: CoreError): CoreError = if (weight(b) > weight(a)) b else a

private fun weight(error: CoreError): Int = when (error.kind) {
    CoreError.NOT_ANSWERING -> 0
    CoreError.PAIRING_NOT_OPEN -> 1
    CoreError.WRONG_CODE -> 3
    else -> 2
}
