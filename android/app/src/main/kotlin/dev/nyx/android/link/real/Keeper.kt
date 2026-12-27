package dev.nyx.android.link.real

import dev.nyx.android.link.Workspace
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Keeps a session with the paired Mac open: connects, takes what the Mac sends, and connects again when the
 * connection is lost.
 */
internal class Keeper(
    private val core: Core,
    private val discovery: Discovery,
    private val phone: Phone,
    pairing: Pairing,
) {
    /** With the addresses as they are known by now. */
    var pairing: Pairing = pairing
        private set

    /** The open session, if there is one. */
    private var handle: Long? = null
    private val wakes = Channel<Unit>(Channel.CONFLATED)

    /** Addresses found on the network where another Mac was, or none. */
    private val strangers = mutableSetOf<String>()

    /** Tries in a row that failed. */
    private var failures = 0

    /** Runs until the Mac says that it does not know this phone. */
    suspend fun run(onUp: (Pairing) -> Unit, onWorkspace: (Workspace) -> Unit, onDown: () -> Unit) {
        var found = emptyList<String>()
        while (true) {
            when (val outcome = connect(found)) {
                is Outcome.Up -> {
                    failures = 0
                    strangers.clear()
                    pairing = pairing.reachedAt(outcome.addr, outcome.session.mac)
                    onUp(pairing)
                    converse(outcome.session.handle, onWorkspace)
                    onDown()
                }
                Outcome.Unpaired -> return
                Outcome.Down -> Unit
            }
            found = pause(pauseAfter(failures++))
        }
    }

    /** Tries at once if there is no session, and makes sure that the one there is still works. */
    suspend fun wake() {
        val open = handle
        if (open != null) {
            if (core.request(open, Request.Ping, PING_MS) is Answer.Ok) return
            // Whoever waits for its events hears that it is over.
            core.close(open)
        }
        failures = 0
        strangers.clear()
        wakes.trySend(Unit)
    }

    suspend fun request(request: Request): Answer<Unit>? = handle?.let { core.request(it, request, REQUEST_MS) }

    private sealed interface Outcome {
        class Up(val addr: String, val session: Session) : Outcome

        data object Unpaired : Outcome

        data object Down : Outcome
    }

    /** Tries every address that is known, then those that were [found]. */
    private suspend fun connect(found: List<String>): Outcome {
        var unpaired = false
        for (addr in pairing.addresses + found) {
            // A session that opens after all has to be closed, so this is not left early.
            val answer = withContext(NonCancellable) {
                core.connect(addr, pairing.credentials, phone.appVersion, CONNECT_MS)
            }
            when (answer) {
                is Answer.Ok -> {
                    if (!currentCoroutineContext().isActive) end(answer.value.handle)
                    currentCoroutineContext().ensureActive()
                    return Outcome.Up(addr, answer.value)
                }
                is Answer.Failed -> when {
                    // Another Mac on the network does not know this phone either, which means nothing.
                    addr in found -> strangers += addr
                    answer.error.kind == CoreError.UNPAIRED -> unpaired = true
                }
            }
        }
        return if (unpaired) Outcome.Unpaired else Outcome.Down
    }

    /** Takes what the Mac sends until the session ends. */
    private suspend fun converse(handle: Long, onWorkspace: (Workspace) -> Unit) {
        this.handle = handle
        try {
            core.request(handle, Request.Watch, REQUEST_MS)
            while (true) {
                when (val event = core.nextEvent(handle, EVENT_MS)) {
                    is Event.Changed -> onWorkspace(event.workspace)
                    is Event.Closed -> return
                    null -> Unit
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

    /**
     * Waits for [ms], or until there is a reason to go on at once. That can be a Mac at an address that is
     * not known yet, which is given then: the paired one may have got another.
     */
    private suspend fun pause(ms: Long): List<String> = withTimeoutOrNull(ms) {
        val woken = wakes.receiveAsFlow().map { emptyList<String>() }
        val moved = if (ms < BROWSE_FROM_MS) {
            emptyFlow()
        } else {
            discovery.macs().map { it - pairing.addresses.toSet() - strangers }.filter { it.isNotEmpty() }
        }
        merge(woken, moved).first()
    }.orEmpty()

    private companion object {
        const val PING_MS = 4_000L

        /** Only how often the wait begins anew. */
        const val EVENT_MS = 60_000L

        /** Shorter pauses are over before a Mac is found. */
        const val BROWSE_FROM_MS = 5_000L
    }
}
