package dev.nyx.android.link.real

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement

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
            val failed: () -> Unit,
        ) : Deed
    }

    private val queue = Channel<Item>(Channel.UNLIMITED)

    /** Taken from the [queue] already, but not done. */
    private var next: Item? = null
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

    /** Sends [request]. When it fails the user is told, and [failed] is called. */
    protected fun act(what: String, request: Request, input: Boolean = false, failed: () -> Unit = {}) {
        queue.trySend(Item.Act(wire.session.value, input, what, request, failed))
    }

    private suspend fun work(item: Item) = when (item) {
        Item.Settle -> settle()
        is Item.Typed -> carry(item, "type", typing(item.text + typedNext(item)))
        is Item.Act -> carry(item, item.what, item.request, item.failed)
    }

    /** What was typed while the last request was on its way goes in one. */
    private fun typedNext(first: Item.Typed): String = buildString {
        while (true) {
            val more = queue.tryReceive().getOrNull() ?: break
            if (more !is Item.Typed || more.on != first.on || first.text.length + length + more.text.length > MOST_TYPED) {
                next = more
                break
            }
            append(more.text)
        }
    }

    private suspend fun carry(deed: Item.Deed, what: String, request: Request, failed: () -> Unit = {}) {
        val answer = wire.ask(request, on = deed.on)
        if (answer !is Answer.Failed) return
        if (deed.input) drop()
        failed()
        wire.tell(couldNot(what, answer.error))
    }

    /** Forgets what was typed since: a command that lacks a piece must not run. */
    private fun drop() {
        val rest = generateSequence(next) { null } + generateSequence { queue.tryReceive().getOrNull() }
        val kept = rest.toList().filterNot { it is Item.Deed && it.input }
        next = null
        kept.forEach { queue.trySend(it) }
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
                    refused("This app does not understand what NyX on the Mac sent.")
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
