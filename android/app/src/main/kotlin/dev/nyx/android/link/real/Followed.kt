package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.words.Words
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.atomic.AtomicInteger

/**
 * One thing the Mac tells about for as long as somebody looks at it: a terminal, a conversation, a repository.
 * It is opened for the first who looks, once more on every new session, and closed after the last one.
 *
 * What is asked of it goes to the Mac one after the other and in order. The user never waits for that.
 */
internal abstract class Followed(protected val wire: Wire) {
    private sealed interface Item {
        data object Settle : Item

        /** Something the user did. [input] goes into a program, so what comes after it makes no sense without it. */
        sealed interface Deed : Item {
            val on: Session?
            val input: Boolean
        }

        class Typed(override val on: Session?, val text: String) : Deed {
            override val input get() = true
        }

        class Act(
            override val on: Session?,
            override val input: Boolean,
            val what: String,
            val request: Request,
            /** A key that is held down did it. */
            val again: Boolean,
            val done: () -> Unit,
            val failed: (Failure) -> Unit,
        ) : Deed
    }

    /** [why] as a sentence for the user. When it is [unsure], the Mac may have done what was asked all the same. */
    protected class Failure(val why: String, val unsure: Boolean)

    private val queue = Channel<Item>(Channel.UNLIMITED)

    /** Taken from the [queue] already, but not done. */
    private var next: Item? = null
    /** How many [Item.Act]s of keys that are held down wait. */
    private val waitingAgain = AtomicInteger()
    private var readers = 0

    /** The session on which the Mac was asked to tell. */
    private var openOn: Session? = null

    /** The Mac told something since it was asked to. */
    private var heard = false

    protected abstract val opening: Request
    protected abstract val closing: Request

    /** What the Mac says to [opening]. It is not given when something newer came first. */
    protected abstract fun opened(result: JsonElement)

    /** The Mac does not open it, and why. */
    protected abstract fun refused(why: String)

    protected abstract fun lost()

    /** The Mac was asked for it anew. */
    protected open fun asked() = Unit

    /** What a text is sent as. */
    protected open fun typing(text: String): Request = error("nothing is typed here")

    init {
        wire.scope.launch { while (true) work(next.also { next = null } ?: queue.receive()) }
    }

    fun enter() {
        wire.scope.launch {
            if (readers++ == 0 && wire.session.value == null) lost()
            queue.send(Item.Settle)
        }
    }

    fun leave() {
        wire.scope.launch {
            readers--
            queue.send(Item.Settle)
        }
    }

    fun up() {
        queue.trySend(Item.Settle)
    }

    fun down() {
        openOn = null
        lost()
    }

    /** Whether an event is meant for this. */
    fun hears(): Boolean {
        heard = true
        return openOn != null
    }

    /** The Mac tells nothing more of its own accord. */
    protected fun ended() {
        openOn = null
    }

    /** Has the Mac say once more all there is. */
    protected fun again() {
        openOn = null
        queue.trySend(Item.Settle)
    }

    protected val isOpen: Boolean get() = openOn != null

    protected fun typed(text: String) {
        val on = wire.session.value
        text.pieces(MOST_TYPED).forEach { queue.trySend(Item.Typed(on, it)) }
    }

    /**
     * Sends [request]. [done] is called when the Mac did it. When it fails the user is told, and [failed] is called. With [again] it is left out when
     * several like it wait: a key that is let go must not run on.
     */
    protected fun act(
        what: String,
        request: Request,
        input: Boolean = false,
        again: Boolean = false,
        done: () -> Unit = {},
        failed: (Failure) -> Unit = {},
    ) {
        if (again && waitingAgain.incrementAndGet() > MOST_AGAIN) {
            waitingAgain.decrementAndGet()
            return
        }
        queue.trySend(Item.Act(wire.session.value, input, what, request, again, done, failed))
    }

    private fun take(): Item? = (next ?: queue.tryReceive().getOrNull())?.also {
        next = null
        if (it is Item.Act && it.again) waitingAgain.decrementAndGet()
    }

    private suspend fun work(item: Item) {
        if (item is Item.Act && item.again) waitingAgain.decrementAndGet()
        when (item) {
            Item.Settle -> settle()
            is Item.Deed -> carry(item)
        }
    }

    private class Sending(
        val what: String,
        val input: Boolean,
        val request: Request,
        val done: () -> Unit = {},
        val failed: (Failure) -> Unit = {},
    )

    /**
     * Sends [first] and whatever else waits already, in order and without a pause for each answer: what the user did
     * while the last requests were on their way takes one more round trip, however much it is.
     */
    private suspend fun carry(first: Item.Deed) {
        val sending = mutableListOf(first.sending())
        while (sending.size < MOST_AT_ONCE) {
            val more = take() ?: break
            if (more !is Item.Deed || more.on != first.on) {
                putBack(more)
                break
            }
            sending += more.sending()
        }
        val begun = first.on != null && first.on == wire.session.value
        val answers = wire.askAll(sending.map { it.request }, first.on)
        var lost = false
        sending.zip(answers).forEach { (sent, answer) ->
            if (answer !is Answer.Failed) return@forEach sent.done()
            val why = wire.words.couldNot(sent.what, answer.error)
            val unsure = begun && answer.error.leavesOpen
            sent.failed(Failure(why, unsure || answer.error.inPrompt))
            // Nothing typed after it arrived as it was meant to either. That is said once.
            if (!sent.input || !lost) wire.tell(if (unsure) wire.words.unheard(sent.request, why) else why)
            lost = lost || sent.input
        }
        if (lost) drop()
    }

    private fun putBack(item: Item) {
        next = item
        if (item is Item.Act && item.again) waitingAgain.incrementAndGet()
    }

    private fun Item.Deed.sending() = when (this) {
        is Item.Typed -> Sending("type", input, typing(text + typedNext(this)))
        is Item.Act -> Sending(what, input, request, done, failed)
    }

    /** What was typed right after it goes in the same request. */
    private fun typedNext(first: Item.Typed): String = buildString {
        while (true) {
            val more = take() ?: break
            if (more !is Item.Typed || more.on != first.on || first.text.length + length + more.text.length > MOST_TYPED) {
                putBack(more)
                break
            }
            append(more.text)
        }
    }

    /** Forgets what was typed since: a command that lacks a piece must not run. */
    private fun drop() {
        val rest = generateSequence { take() }.toList()
        rest.filterNot { it is Item.Deed && it.input }.forEach { queue.trySend(it) }
    }

    private suspend fun settle() {
        val session = wire.session.value
        val before = openOn
        when {
            readers > 0 && session != null && before != session -> open(session)
            readers <= 0 && before != null -> {
                openOn = null
                wire.ask(closing, on = before)
            }
        }
    }

    private suspend fun open(session: Session) {
        openOn = session
        heard = false
        asked()
        val answer = wire.ask(opening, on = session)
        if (openOn != session) return
        when {
            answer is Answer.Ok -> if (!heard) {
                try {
                    opened(answer.value)
                } catch (e: IllegalArgumentException) {
                    refused(wire.words.text(R.string.link_sent_not_understood))
                }
            }
            (answer as Answer.Failed).error.kind == CoreError.REFUSED -> {
                openOn = null
                refused(answer.error.text.orEmpty())
            }
            else -> {
                openOn = null
                wire.scope.launch {
                    delay(AGAIN_MS)
                    queue.send(Item.Settle)
                }
            }
        }
    }

    private companion object {
        /** Characters. The Mac takes 4 KiB, and none has more than 3 bytes. */
        const val MOST_TYPED = 1_000

        /** The library takes 64 that wait to be sent, for everything there is. */
        const val MOST_AT_ONCE = 32

        /** What still comes after a key is let go: a fifth of a second of it. */
        const val MOST_AGAIN = 4

        /** After a try that got no answer. */
        const val AGAIN_MS = 2_000L
    }
}

/** This text in pieces of [most] characters or fewer. None ends in the middle of an emoji. */
internal fun String.pieces(most: Int): List<String> {
    val pieces = mutableListOf<String>()
    var start = 0
    while (start < length) {
        var end = minOf(start + most, length)
        if (end < length && this[end - 1].isHighSurrogate()) end--
        pieces += substring(start, end)
        start = end
    }
    return pieces
}

/** [why] there was no word on what came of a [request], which the Mac may have done. */
private fun Words.unheard(request: Request, why: String): String = when (request) {
    is Request.AgentApprove, is Request.AgentDeny, is Request.AgentChoose -> answerMayBeThere(why)
    is Request.AgentReply -> "$why ${text(R.string.agent_may_have_it)}"
    else -> mayBeDone(why)
}
