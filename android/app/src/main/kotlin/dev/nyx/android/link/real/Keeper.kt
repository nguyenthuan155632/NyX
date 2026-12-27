package dev.nyx.android.link.real

import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonElement

/**
 * Keeps a session with the paired Mac open: connects, takes what the Mac sends, and connects again when the
 * connection is lost.
 */
internal class Keeper(
    private val core: Core,
    private val rules: DialRules,
    private val phone: Phone,
    pairing: Pairing,
    private val on: Listener,
    /** Outlives this, for a try that nobody waits for any more. It runs one thing at a time, and this runs there too. */
    private val scope: CoroutineScope,
    /** In milliseconds, from anywhere. */
    private val clock: () -> Long = SystemClock::uptimeMillis,
) {
    interface Listener {
        fun up(pairing: Pairing, session: Session)
        fun event(event: Event)

        /** The Mac had nothing to say for [EVENT_MS], and the session is still open. */
        fun quiet()

        fun down()

        /** The Mac speaks another version. */
        fun otherVersion()

        /** The Mac says that it does not know this phone. */
        fun unknown()
    }

    /** With the addresses as they are known by now. */
    var pairing: Pairing = pairing
        private set

    /** The open session, if there is one. */
    private var handle: Long? = null
    private val wakes = Channel<Unit>(Channel.CONFLATED)

    /** Tries in a row that failed. */
    private var failures = 0

    /** The same, and no matter who asked for one of them. */
    private var tries = 0

    /** How long the Mac took lately to answer, more or less: a far one is not a silent one. */
    private var tripMs = 0L

    /** How long the last connection took to open, twice: what the next one is given at least. */
    private var openMs = CONNECT_MS

    private fun patience(least: Long) = (tripMs * 3).coerceIn(least, LATE_MS)

    private suspend fun timed(handle: Long, request: Request, timeoutMs: Long): Answer<JsonElement> {
        val since = clock()
        val answer = core.request(handle, request, timeoutMs)
        // A slow one counts at once, and is forgotten over the next few.
        if (answer is Answer.Ok) tripMs = maxOf(clock() - since, tripMs / 2)
        return answer
    }

    /** Runs until it is cancelled, whatever the Mac says. */
    suspend fun run(): Nothing {
        var unknown = 0
        while (true) {
            val outcome = connect()
            unknown = if (outcome == Outcome.Unknown) unknown + 1 else 0
            when (outcome) {
                is Outcome.Up -> {
                    failures = 0
                    pairing = pairing.reachedAt(outcome.addr, outcome.session.mac)
                    on.up(pairing, outcome.session)
                    converse(outcome.session.handle)
                    on.down()
                }
                Outcome.Unknown -> on.unknown()
                Outcome.OtherVersion -> on.otherVersion()
                Outcome.Down -> on.down()
            }
            // Then only pairing again helps. Whoever wants to know better opens the app or presses a button.
            if (unknown >= UNKNOWN_TRIES) wakes.receive() else withTimeoutOrNull(pauseAfter(failures++)) { wakes.receive() }
        }
    }

    /** Tries at once if there is no session, and makes sure that the one there is still works. */
    suspend fun wake() {
        val open = handle
        if (open != null) {
            if (timed(open, Request.Ping, patience(PING_MS)) is Answer.Ok) return
            // Whoever waits for its events hears that it is over.
            core.close(open)
        }
        failures = 0
        wakes.trySend(Unit)
    }

    /**
     * Asks the Mac for a sign of life. False when there was none, and the session is still there: [SILENCE_S] ends it. An
     * answer can still come after it was [silent].
     */
    suspend fun answers(silent: () -> Unit): Boolean = coroutineScope {
        val open = handle ?: return@coroutineScope true
        val waits = launch {
            delay(patience(LOOK_MS))
            silent()
        }
        val answer = timed(open, Request.Ping, LATE_MS)
        waits.cancel()
        (answer as? Answer.Failed)?.error?.kind != CoreError.TIMED_OUT || handle != open
    }

    suspend fun request(request: Request): Answer<JsonElement>? = handle?.let { core.request(it, request, REQUEST_MS) }

    private sealed interface Outcome {
        class Up(val addr: String, val session: Session) : Outcome

        data object Unknown : Outcome

        data object OtherVersion : Outcome

        data object Down : Outcome
    }

    /**
     * Tries every address that is known. Each second time they get longer to answer: opening takes several round trips, and
     * a Mac far away would never be reached. The tries between are short, for the addresses where nothing is. A long one is
     * left when somebody asks for the Mac meanwhile, or the network is another one: it began on the one before.
     */
    private suspend fun connect(): Outcome {
        var outcome: Outcome = Outcome.Down
        val long = ++tries % 2 == 0
        val timeoutMs = if (long) LONG_CONNECT_MS else openMs
        for (addr in rules.among(pairing.addresses)) {
            val since = clock()
            when (val answer = dial(addr, timeoutMs, leave = long)) {
                null -> {
                    // The next try follows at once.
                    wakes.trySend(Unit)
                    return outcome
                }
                is Answer.Ok -> {
                    openMs = ((clock() - since) * 2).coerceIn(CONNECT_MS, LONG_CONNECT_MS)
                    tries = 0
                    return Outcome.Up(addr, answer.value)
                }
                is Answer.Failed -> when (answer.error.kind) {
                    CoreError.UNPAIRED -> outcome = Outcome.Unknown
                    CoreError.VERSION -> outcome = Outcome.OtherVersion
                }
            }
        }
        return outcome
    }

    /**
     * Null when it was left, which happens only if it may [leave], and not before it had as long as a short one. Nothing can
     * stop the call itself: a session that it opens after that is closed.
     */
    private suspend fun dial(addr: String, timeoutMs: Long, leave: Boolean): Answer<Session>? {
        val since = clock()
        val call = scope.async { core.connect(addr, pairing.credentials, phone.appVersion, timeoutMs) }
        var answer: Answer<Session>? = null
        try {
            answer = select {
                call.onAwait { it }
                if (leave) wakes.onReceive { null }
            } ?: withTimeoutOrNull(openMs - (clock() - since)) { call.await() }
            return answer
        } finally {
            if (answer == null) scope.launch { (call.await() as? Answer.Ok)?.let { core.close(it.value.handle) } }
        }
    }

    /** Takes what the Mac sends until the session ends. */
    private suspend fun converse(handle: Long) {
        this.handle = handle
        try {
            timed(handle, Request.Watch, REQUEST_MS)
            while (true) {
                when (val event = core.nextEvent(handle, EVENT_MS)) {
                    is Event.Closed -> return
                    null -> on.quiet()
                    else -> on.event(event)
                }
            }
        } finally {
            end(handle)
        }
    }

    private suspend fun end(handle: Long) {
        this.handle = null
        withContext(NonCancellable) { core.close(handle) }
    }

    companion object {
        /** For a Mac that is near. */
        private const val PING_MS = 4_000L
        private const val LOOK_MS = 6_000L

        /** For the farthest one. */
        private const val LATE_MS = 15_000L

        /** Between two of [answers], while somebody looks. */
        const val CHECK_MS = 10_000L

        /** How often in a row a Mac says that it does not know this phone before it is believed. */
        private const val UNKNOWN_TRIES = 5

        /** How often the wait begins anew. */
        const val EVENT_MS = 30_000L

        /** The library ends a session in which the Mac did not even answer a ping for this long. */
        const val SILENCE_S = 45L
    }
}
