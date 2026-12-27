package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.Upload
import dev.nyx.android.link.Workspace
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger

/**
 * The session of [RustLink] for everything that goes on beside it: the terminals, the conversations, the
 * repositories and the reviews. There is one session at a time, and every one is another.
 *
 * [scope] has to run one thing at a time. Whoever is told of something here is told there.
 */
internal class Wire(
    private val core: Core,
    val scope: CoroutineScope,
    val workspace: StateFlow<Workspace?>,
    val now: () -> Long,
    val words: Words,
    /** Shows the user a sentence. */
    val tell: (String) -> Unit,
) {
    interface Taker {
        fun take(event: Event)

        /** Another session is open. The Mac sends nothing on it before it is asked to. */
        fun up()

        fun down()

        /** There is another Mac now, or none. */
        fun forget()
    }

    private val takers = CopyOnWriteArrayList<Taker>()
    private val _session = MutableStateFlow<Session?>(null)
    val session: StateFlow<Session?> = _session.asStateFlow()

    private val sending = AtomicInteger()

    /** A picture is on its way up. It says by itself how far it is, and what is asked meanwhile may have to wait for it. */
    val uploading: Boolean get() = sending.get() > 0

    /** When the last session ended, in Unix seconds. */
    var lostAt: Long? = null
        private set

    fun add(taker: Taker) {
        takers += taker
    }

    fun up(session: Session) {
        _session.value = session
        takers.forEach { it.up() }
    }

    fun down() {
        if (_session.value == null) return
        _session.value = null
        lostAt = now()
        takers.forEach { it.down() }
    }

    fun forget() {
        down()
        lostAt = null
        takers.forEach { it.forget() }
    }

    fun take(event: Event) = takers.forEach { it.take(event) }

    /** On the session [on] and no other, as what is asked for may make no sense on a later one. */
    suspend fun ask(
        request: Request,
        timeoutMs: Long = REQUEST_MS,
        on: Session? = session.value,
    ): Answer<JsonElement> {
        if (on == null || on != session.value) return Answer.Failed(CoreError(CoreError.CLOSED))
        return core.request(on.handle, request, timeoutMs)
    }

    /** Several in order, for the time of one. */
    suspend fun askAll(requests: List<Request>, on: Session?): List<Answer<JsonElement>> {
        if (on == null || on != session.value) return requests.map { Answer.Failed(CoreError(CoreError.CLOSED)) }
        return core.requestAll(on.handle, requests, REQUEST_MS)
    }

    /** Sends a picture or another file. [timeoutMs] is for each step of it. */
    suspend fun upload(what: Upload, timeoutMs: Long, onSent: (Int) -> Unit): Answer<Uploaded> {
        val on = session.value ?: return Answer.Failed(CoreError(CoreError.CLOSED))
        sending.incrementAndGet()
        try {
            return core.upload(on.handle, what, timeoutMs, onSent)
        } finally {
            sending.decrementAndGet()
        }
    }

    /** The same for a caller that only wants to have it. [what] is what the user wanted, as in "read the diff". */
    suspend inline fun <reified T> read(what: String, request: Request, timeoutMs: Long = REQUEST_MS): Result<T> {
        val on = session.value
        return when (val answer = ask(request, timeoutMs, on)) {
            is Answer.Failed -> Result.failure(NotDone(words.couldNot(what, answer.error), unsure = on != null && answer.error.leavesOpen))
            is Answer.Ok -> try {
                Result.success(CoreJson.read<T>(answer.value))
            } catch (e: IllegalArgumentException) {
                // It was no refusal.
                Result.failure(NotDone(words.text(R.string.link_not_understood, what), unsure = true))
            }
        }
    }

    /** For what has no answer but that it was done. */
    suspend fun act(what: String, request: Request, timeoutMs: Long = REQUEST_MS): Result<Unit> {
        val on = session.value
        return when (val answer = ask(request, timeoutMs, on)) {
            is Answer.Failed -> Result.failure(NotDone(words.couldNot(what, answer.error), unsure = on != null && answer.error.leavesOpen))
            is Answer.Ok -> Result.success(Unit)
        }
    }
}

/** The Mac did not do it, or nobody knows whether it did when it is [unsure]. The message is a sentence for the user. */
internal class NotDone(message: String, val unsure: Boolean = false) : Exception(message)
