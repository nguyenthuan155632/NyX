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

        /** The Mac has it. */
        data object Sent : State

        /** The answer was lost, as [message] says. It is never sent again by itself. */
        data class Unsure(val message: String) : State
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

/**
 * What was said to one agent and is not in what the Mac tells yet. It outlives the page, not the app: after that the
 * conversation shows only what the Mac has. Everything here runs on the main thread.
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
    private var known = emptySet<String>()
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
        places = emptyMap()
        told = emptyList()
        turns = emptyMap()
        known = emptySet()
        read = null
    }

    /** The Mac tells [items], and [found] is what [placesOf] says of them. Gives those that are there now. */
    fun tell(items: List<AgentItem>, found: Map<String, String>): List<Echo> {
        if (items !== read) known = items.mapTo(HashSet()) { it.id }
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
    }
}
