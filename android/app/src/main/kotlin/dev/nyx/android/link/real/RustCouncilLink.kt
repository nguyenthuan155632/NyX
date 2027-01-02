package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilOutcome
import dev.nyx.android.link.CouncilPoint
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilTurns
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.WorkspaceJson
import java.io.ByteArrayOutputStream
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

/**
 * The Councils of a real Mac. An act is kept in [store] before it is sent, so that nothing that was done here is ever
 * forgotten without a word, and nothing is done twice.
 */
internal class RustCouncilLink(private val wire: Wire, private val core: Core, private val store: TapStore) : CouncilLink {
    private val _councils = MutableStateFlow<Loaded<List<CouncilEntry>>>(Loaded.Loading)
    override val councils: StateFlow<Loaded<List<CouncilEntry>>> = _councils.asStateFlow()

    private val _taps = MutableStateFlow(emptyList<CouncilTap>())
    override val taps: StateFlow<List<CouncilTap>> = _taps.asStateFlow()

    private val stepping = Mutex()

    private val list = object : Watched(wire, Request.CouncilWatch(), Request.CouncilUnwatch()) {
        override fun lost() = _councils.update { it.old() }

        override fun refused(why: String) {
            _councils.value = Loaded.Failed(wire.words.sentence(why))
        }
    }
    private val each = ConcurrentHashMap<Key, One>()

    private data class Key(val council: String, val branch: String?)

    private class One(wire: Wire, key: Key) :
        Watched(wire, Request.CouncilWatch(key.council, key.branch), Request.CouncilUnwatch(key.council, key.branch)) {
        val value = MutableStateFlow<Loaded<CouncilView>>(Loaded.Loading)

        override fun lost() = value.update { it.old() }

        override fun refused(why: String) {
            value.value = Loaded.Failed(wire.words.sentence(why))
        }

        /** The Mac sends a Council only when it is another one. After an act without an answer it has to be seen anyway. */
        suspend fun anew() {
            if (!isOpen) return
            ended()
            wire.ask(closing)
            again()
        }
    }

    init {
        list.whileRead(_councils)
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                when (event) {
                    is Event.Councils -> if (list.hears()) _councils.value = event.councils
                    is Event.Council -> each[Key(event.council, event.branch)]?.run { if (hears()) show(Key(event.council, event.branch), this, event.view) }
                    else -> Unit
                }
            }

            override fun up() = all().forEach { it.up() }
            override fun down() = all().forEach { it.down() }
            override fun forget() {
                _councils.value = Loaded.Loading
                each.values.forEach { it.value.value = Loaded.Loading }
                wire.scope.launch {
                    stepping.withLock {
                        store.write("")
                        _taps.value = emptyList()
                    }
                }
            }
        })
        wire.scope.launch { step(CouncilStep.Reopened) }
    }

    private fun all(): List<Watched> = each.values + list

    private fun show(key: Key, one: One, view: Loaded<JsonElement>) {
        one.value.value = when (view) {
            Loaded.Loading -> Loaded.Loading
            is Loaded.Failed -> view
            is Loaded.Ready -> try {
                Loaded.Ready(CoreJson.read<CouncilView>(view.value), view.stale, view.readAt)
            } catch (e: IllegalArgumentException) {
                Loaded.Failed(wire.words.text(R.string.link_sent_not_understood))
            }
        }
        if (view is Loaded.Ready && !view.stale && _taps.value.any { it.council == key.council }) {
            wire.scope.launch { step(CouncilStep.Seen(key.council, key.branch, view.value, wire.now() * 1000)) }
        }
    }

    override fun council(council: String, branch: String?): StateFlow<Loaded<CouncilView>> = Key(council, branch).let { key ->
        each.computeIfAbsent(key) { One(wire, key).also { it.whileRead(it.value) } }.value.asStateFlow()
    }

    override suspend fun turns(council: String, branch: String?, decision: String, before: Long?): Result<CouncilTurns> =
        wire.read(wire.words.text(R.string.do_read_the_talk), Request.CouncilTurns(council, branch, decision, before, TURNS))

    override suspend fun point(council: String, branch: String?, id: String): Result<CouncilPoint> = thing(council, branch, id)

    override suspend fun evidence(council: String, branch: String?, id: String): Result<CouncilEvidence> = thing(council, branch, id)

    @Serializable
    private data class Piece(val from: Long = 0, val bytes: Long = 0, val part: String = "")

    /** It comes in pieces, each a part of one JSON text. When it changes on the way the pieces do not fit, and it is read once more. */
    private suspend inline fun <reified T> thing(council: String, branch: String?, id: String): Result<T> {
        val what = wire.words.text(R.string.do_read_the_point)
        repeat(2) {
            val text = text(what, council, branch, id).getOrElse { return Result.failure(it) }
            if (text != null) {
                try {
                    return Result.success(WorkspaceJson.decodeFromString<T>(text))
                } catch (e: IllegalArgumentException) {
                    // Another wording came between two pieces.
                }
            }
        }
        return Result.failure(NotDone(wire.words.text(R.string.link_not_understood, what)))
    }

    /** Null when it became another one while it was read. */
    private suspend fun text(what: String, council: String, branch: String?, id: String): Result<String?> {
        val all = ByteArrayOutputStream()
        var bytes = -1L
        while (bytes < 0 || all.size() < bytes) {
            val piece = wire.read<Piece>(what, Request.CouncilThing(council, branch, id, all.size().toLong(), PIECE)).getOrElse { return Result.failure(it) }
            if (piece.from != all.size().toLong() || piece.part.isEmpty() || bytes >= 0 && piece.bytes != bytes) return Result.success(null)
            bytes = piece.bytes
            all.write(piece.part.encodeToByteArray())
        }
        return Result.success(all.toString(Charsets.UTF_8.name()))
    }

    override suspend fun act(council: String, branch: String?, what: JsonElement): CouncilOutcome {
        val on = wire.session.value ?: return CouncilOutcome.NotSent(offline())
        return carry(on) { step(CouncilStep.Tap(council, branch, what, wire.now() * 1000)) }
    }

    override suspend fun again(op: String): CouncilOutcome {
        val on = wire.session.value ?: return CouncilOutcome.NotSent(offline())
        return carry(on) { step(CouncilStep.Again(op, wire.now() * 1000)) }
    }

    override suspend fun letGo(op: String) {
        step(CouncilStep.Forget(op))
    }

    private fun offline() = wire.words.text(R.string.council_mac_away)

    /** In the scope of the link, as what has begun has to be heard out, also when the page is left. */
    private suspend fun carry(on: Session, begin: suspend () -> Answer<CouncilStepped>): CouncilOutcome = wire.scope.async {
        val stepped = when (val answer = begin()) {
            is Answer.Failed -> return@async CouncilOutcome.NotSent(wire.words.sentence(answer.error.text.orEmpty()))
            is Answer.Ok -> answer.value
        }
        val sent = stepped.send ?: return@async CouncilOutcome.NotSent(wire.words.text(R.string.council_changed_since))
        send(on, sent)
    }.await()

    private suspend fun send(on: Session, sent: Request.CouncilAct): CouncilOutcome {
        val what = wire.words.text(R.string.do_tell_the_council)
        return when (val answer = wire.ask(sent, on = on)) {
            is Answer.Ok -> {
                step(CouncilStep.Answered(sent.op, answer.value))
                val told = try {
                    CoreJson.read<CouncilAnswer>(answer.value)
                } catch (e: IllegalArgumentException) {
                    return CouncilOutcome.Unheard(wire.words.text(R.string.link_not_understood, what))
                }
                if (told.ok) CouncilOutcome.Done(told.revision) else CouncilOutcome.Refused(told.say.orEmpty(), told.isStale)
            }
            is Answer.Failed -> if (answer.error.leavesOpen) {
                step(CouncilStep.Lost(sent.op))
                // The link may be there still. Without one this is done when there is another.
                wire.scope.launch { each[Key(sent.council, sent.branch)]?.anew() }
                CouncilOutcome.Unheard(wire.words.couldNot(what, answer.error))
            } else {
                step(CouncilStep.Forget(sent.op))
                CouncilOutcome.NotSent(wire.words.couldNot(what, answer.error))
            }
        }
    }

    /** One after the other, and what is to be kept is kept before anybody acts on it. */
    private suspend fun step(step: CouncilStep): Answer<CouncilStepped> = withContext(NonCancellable) {
        stepping.withLock {
            val before = store.read()
            if (before.isEmpty() && step !is CouncilStep.Tap) return@withLock Answer.Failed(CoreError(CoreError.OTHER))
            core.councilTaps(before, step).also { answer ->
                if (answer !is Answer.Ok) return@also
                val kept = CoreJson.read<KeptTaps>(answer.value.taps).taps
                store.write(if (kept.isEmpty()) "" else answer.value.taps.toString())
                _taps.value = kept
            }
        }
    }

    private companion object {
        const val TURNS = 20
        const val PIECE = 64 * 1024
    }
}

/** What the rules of the Council said to an act. */
@Serializable
internal data class CouncilAnswer(val ok: Boolean = false, val revision: String? = null, val error: String? = null, val say: String? = null) {
    /** What was named is not in force any more. */
    val isStale: Boolean get() = error?.startsWith("stale") == true
}
