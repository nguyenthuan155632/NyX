package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.Feature
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.Untyped
import dev.nyx.android.link.with
import dev.nyx.android.words.Words
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.ConcurrentHashMap

/** Pictures of a real Mac. What nobody looks at is not watched; the notes are, on every session. */
internal class RustLookLink(private val wire: Wire) : LookLink {
    private val sights = ConcurrentHashMap<LookTarget, Sight>()
    private val places = Semaphore(LookLink.MOST_WATCHED)

    /** The Mac does four things at a time that take long, and pictures of the conversations are among them. */
    private val turns = Semaphore(2)

    private val _notes = MutableStateFlow<List<PhoneNote>>(emptyList())
    override val notes: StateFlow<List<PhoneNote>> = _notes.asStateFlow()

    init {
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                when (event) {
                    is Event.Look -> sights[event.target]?.run { if (hears()) shows(event.shot) }
                    is Event.LookFailed -> sights[event.target]?.run { if (hears()) refused(event.error) }
                    is Event.Note -> _notes.update { it.with(event.note) }
                    else -> Unit
                }
            }

            override fun up() {
                sights.values.forEach { it.up() }
                if (Feature.Look.id in wire.session.value?.features.orEmpty()) watchNotes()
            }

            override fun down() = sights.values.forEach { it.down() }
            override fun forget() {
                _notes.value = emptyList()
            }
        })
    }

    /** All there are come again. Those the Mac has forgotten meanwhile do not. */
    private fun watchNotes() {
        _notes.value = emptyList()
        wire.scope.launch { wire.ask(Request.NotesWatch) }
    }

    override suspend fun targets(): Result<List<LookOffer>> =
        ask<List<WireOffer>, _>("read what there is to look at", Request.LookTargets) { offers -> offers.mapNotNull { it.offer() } }

    override suspend fun shot(target: LookTarget, maxSide: Int): Result<LookShot> = turns.withPermit {
        ask<WireShot, _>(wire.words.text(R.string.do_take_a_picture), Request.LookShot(target, maxSide), PICTURE_MS) { it.shot() }
    }

    override fun watch(target: LookTarget, maxSide: Int, everyMs: Long): Flow<LookNews> = flow {
        places.withPermit {
            val sight = sights.computeIfAbsent(target) { Sight(wire, it) }
            sight.look(maxSide, everyMs)
            try {
                emitAll(sight.news)
            } finally {
                sight.lookAway()
            }
        }
    }

    override fun again(target: LookTarget) {
        sights[target]?.retry()
    }

    override suspend fun act(target: LookTarget, act: LookAct): Result<Unit> {
        val requests = act.requests(target)
        for ((at, request) in requests.withIndex()) {
            val begun = wire.session.value != null
            val answer = wire.ask(request)
            if (answer !is Answer.Failed) continue
            val why = wire.words.said(wire.words.text(R.string.do_do_that), answer.error)
            val unsure = begun && answer.error.leavesOpen
            if (act !is LookAct.Text) return Result.failure(NotDone(if (unsure) wire.words.mayBeDone(why) else why, unsure))
            // What came before it is in the page.
            val rest = requests.drop(at).joinToString("") { (it as Request.LookText).text }
            return Result.failure(Untyped(if (unsure) "$why ${wire.words.text(R.string.look_may_be_there)}" else why, rest))
        }
        return Result.success(Unit)
    }

    override suspend fun notePicture(note: Long, maxSide: Int): Loaded<PictureData> = turns.withPermit {
        ask<WireShot, _>(wire.words.text(R.string.do_read_the_picture), Request.NotePicture(note, maxSide), PICTURE_MS) { it.picture() }
            .fold({ Loaded.Ready(it) }, { Loaded.Failed(it.message.orEmpty()) })
    }

    override suspend fun clearNotes(): Result<Unit> =
        wire.act(wire.words.text(R.string.do_clear_them), Request.NotesClear)
            .onSuccess { _notes.value = emptyList() }
            // The page only has the notes to show, which stay.
            .onFailure { wire.tell(wire.words.told(it)) }

    private suspend inline fun <reified T, R> ask(
        what: String,
        request: Request,
        timeoutMs: Long = REQUEST_MS,
        read: (T) -> R,
    ): Result<R> = when (val answer = wire.ask(request, timeoutMs)) {
        is Answer.Failed -> Result.failure(NotDone(wire.words.said(what, answer.error)))
        is Answer.Ok -> try {
            Result.success(read(CoreJson.read<T>(answer.value)))
        } catch (e: IllegalArgumentException) {
            Result.failure(NotDone(wire.words.text(R.string.link_not_understood, what)))
        }
    }

    private companion object {
        const val PICTURE_MS = 30_000L
    }
}

/** The Mac's own words when it said no: they tell the person what to do. */
private fun Words.said(what: String, error: CoreError): String {
    val told = error.text?.takeIf { error.kind == CoreError.REFUSED && it.isNotBlank() }
    return told?.let(::sentence) ?: couldNot(what, error)
}

/** One target while it is watched. */
private class Sight(wire: Wire, private val target: LookTarget) : Followed(wire) {
    val news = MutableStateFlow<LookNews>(LookNews.Waiting)
    private var lookers = 0

    @Volatile
    private var how: Request = Request.LookUnwatch(target)
    override val opening: Request get() = how
    override val closing: Request = Request.LookUnwatch(target)

    @Synchronized
    fun look(maxSide: Int, everyMs: Long) {
        val asked = Request.LookWatch(target, maxSide, everyMs)
        val other = lookers > 0 && how != asked
        how = asked
        lookers++
        enter()
        if (other) retry()
    }

    /** The last picture is let go: it is large, and would be an old one next time. */
    @Synchronized
    fun lookAway() {
        if (--lookers == 0) news.value = LookNews.Waiting
        leave()
    }

    fun retry() {
        wire.scope.launch { again() }
    }

    /** What still comes after the last one looked away is not kept. */
    @Synchronized
    private fun tell(what: LookNews) {
        if (lookers > 0) news.value = what
    }

    fun shows(shot: WireShot) = try {
        tell(LookNews.Shot(shot.shot()))
    } catch (e: IllegalArgumentException) {
        tell(LookNews.Refused(wire.words.text(R.string.link_picture_not_understood)))
    }

    override fun opened(result: JsonElement) = Unit

    public override fun refused(why: String) = tell(LookNews.Refused(wire.words.sentence(why)))

    override fun lost() = tell(LookNews.Lost)
}
