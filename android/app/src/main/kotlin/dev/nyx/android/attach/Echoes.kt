package dev.nyx.android.attach

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.Upload
import kotlinx.serialization.Serializable

/** What the person said, from Send until the conversation of the Mac has it. */
data class Echo(
    val number: Int,
    val text: String,
    /** The pictures and files that go with it, as they are on this phone. */
    val attached: List<Attached>,
    /** The items that were there before it. */
    val known: Set<String>,
    val state: State,
    /** Which it was among all that were sent. One that waited for its pictures goes after what was sent meanwhile. */
    val turn: Int = number,
) {
    sealed interface State {
        /** Its pictures and files are not all on the Mac, so it was not sent. */
        data object Waiting : State

        /** No word came back yet. */
        data object Sending : State

        /** A new agent is to have it first. The Mac types it once that is ready, or never, and does not say so. */
        data object First : State

        /** The Mac has it. */
        data object Sent : State

        /**
         * The answer was lost, as [message] says. It is never sent again by itself. With [missed] nothing went wrong on the
         * way: the Mac let go of it.
         */
        data class Unsure(val message: String, val missed: Boolean = false) : State
    }

    /** What its row in the conversation is called, also when the prompt of the Mac has taken its place. */
    val id: String get() = "echo $number"

    val prompt: Prompt
        get() {
            val (pictures, files) = attached.partition { it.kind == Upload.Kind.Picture }
            return Prompt(
                id,
                text,
                pictures.map { PictureRef("$LOCAL${it.id}", source = PictureRef.Source.Prompt, width = it.thumb?.width, height = it.thumb?.height) },
                files.map { SentFile(it.name.orEmpty(), it.size) },
            )
        }

    internal companion object {
        const val LOCAL = "local "
    }
}

/** What the system keeps of an [Echo] when it ends the app: neither its pictures, nor what became of it since. */
@Serializable
data class Kept(
    val text: String,
    /** The last items that were there when it was kept. */
    val after: List<String> = emptyList(),
    val sent: Boolean = false,
    /** Why it may not have been sent, when that was known already. */
    val why: String? = null,
)

/**
 * What was said to one agent and is not in what the Mac tells yet. It outlives the page, and the app as [kept]. Everything here runs on the main thread.
 */
@Stable
class Echoes {
    /** The oldest first. */
    var all by mutableStateOf(emptyList<Echo>())
        private set

    /** The echo whose place a prompt of the Mac took, by the id of the prompt. */
    var places by mutableStateOf(emptyMap<String, String>())
        private set

    /** Those that were told, for their pictures: those of the Mac have to be read first. */
    internal var told = emptyList<Echo>()
        private set
    private var known by mutableStateOf(emptySet<String>())

    /** What is on its way without a row of its own: an answer, or a command that opens a menu. Nobody sees these here. */
    private var unseen by mutableStateOf(emptyMap<Int, String>())
    private var read: List<AgentItem>? = null

    /** When those that have a place were sent. */
    private var turns = emptyMap<String, Int>()
    private var last = 0

    operator fun get(id: String): Echo? = all.find { it.id == id }

    fun add(text: String, attached: List<Attached> = emptyList(), state: Echo.State = Echo.State.Sending): String {
        val echo = Echo(++last, text, attached, known, state)
        all = all + echo
        return echo.id
    }

    /** Keeps [text] until it is [heard] of, should the system end the app before that. */
    fun sends(text: String): Int = (++last).also { unseen = unseen + (it to text) }

    /** Word came back of what [sends] gave this [number]. */
    fun heard(number: Int) {
        unseen = unseen - number
    }

    /** What has to be there again after the system ended the app. */
    fun kept(): List<Kept> {
        if (all.isEmpty() && unseen.isEmpty()) return emptyList()
        // It is none of those that are there now, or it would have its place.
        val newest = known.toList().takeLast(NEWEST)
        return all.filter { it.text.isNotBlank() }.map { Kept(it.text, newest.ifEmpty { it.known.toList() }, it.state == Echo.State.Sent, (it.state as? Echo.State.Unsure)?.message) } +
            unseen.values.map { Kept(it, newest) }
    }

    /** Nobody knows here what became of those since, so they wait for their prompt or for the person. [why] says so. */
    fun again(kept: List<Kept>, why: String) = kept.forEach {
        all = all + Echo(++last, it.text, emptyList(), it.after.toSet(), if (it.sent) Echo.State.Sent else Echo.State.Unsure(it.why ?: why))
    }

    /**
     * What was to be told [First][Echo.State.First] is not there after all that time. Not every command leaves a trace: one goes
     * without a word when something else came into the conversation since.
     */
    fun giveUp(id: String, why: String) {
        val echo = this[id]?.takeIf { it.state == Echo.State.First } ?: return
        val went = echo.text.startsWith("/") && known.any { it !in echo.known }
        if (went) remove(id) else change(id, Echo.State.Unsure(why, missed = true))
    }

    fun change(id: String, state: Echo.State) {
        val echo = this[id] ?: return
        if (echo.state != Echo.State.Waiting || state == Echo.State.Waiting) return replace(id) { it.copy(state = state) }
        // It is sent only now: what came while it waited is not it, and stands before it.
        all = all.filter { it.id != id } + echo.copy(state = state, known = known, turn = ++last)
    }

    /** They are prepared by now. */
    fun show(id: String, attached: List<Attached>) = replace(id) { it.copy(attached = attached) }

    private fun replace(id: String, with: (Echo) -> Echo) {
        if (this[id] != null) all = all.map { if (it.id == id) with(it) else it }
    }

    fun remove(id: String) {
        all = all.filter { it.id != id }
    }

    fun clear() {
        all = emptyList()
        unseen = emptyMap()
        places = emptyMap()
        told = emptyList()
        turns = emptyMap()
        known = emptySet()
        read = null
    }

    /** The Mac tells [items], and [found] is what [placesOf] says of them. Gives those that are there now. */
    fun tell(items: List<AgentItem>, found: Map<String, String>): List<Echo> {
        if (items !== read) known = items.mapTo(LinkedHashSet()) { it.id }
        read = items
        if (found == places) return emptyList()
        val there = found.values.toSet()
        val new = all.filter { it.id in there }
        all = all - new.toSet()
        turns = turns.filterKeys { it in there } + new.associate { it.id to it.turn }
        told = (told + new.filter { it.attached.isNotEmpty() }).takeLast(KEPT)
        places = found
        return new
    }

    /**
     * After a while: what took the place of an echo without having its words, and what the Mac will never tell. One that the
     * agent missed says so, with [why]. When the agent has had nothing to do for [long], nothing more is to come.
     */
    fun settle(items: List<AgentItem>, idle: Boolean, long: Boolean = false, why: String = ""): List<Echo> {
        val settled = settled(items, all, places, idle, long, turns)
        if (settled.over.isNotEmpty()) all = all.filter { it.id !in settled.over }
        settled.missed.forEach { change(it, Echo.State.Unsure(why)) }
        return tell(items, settled.places)
    }

    /** The pictures on this phone that went with the prompt that is called [id] here. */
    internal fun pictures(id: String): List<Attached> = (all + told).find { it.id == id }?.attached.orEmpty().filter { it.kind == Upload.Kind.Picture }

    private companion object {
        const val KEPT = 20

        /** One of them can be taken back at the Mac. */
        const val NEWEST = 8
    }
}
