package dev.nyx.android.council

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilPoint
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilTurns
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** One point with all of its words, and what was said about it. An empty [decision] is the talk about nothing in particular. */
class PointModel(
    private val council: String,
    private val branch: String?,
    val decision: String,
    private val link: CouncilLink,
    private val words: Words,
    private val saved: SavedStateHandle,
) : ViewModel() {
    var point by mutableStateOf<Loaded<CouncilPoint>>(Loaded.Loading)
        private set

    /** The oldest first. */
    var turns by mutableStateOf<Loaded<List<CouncilTurn>>>(Loaded.Loading)
        private set

    /** There are older ones on the Mac. */
    var more by mutableStateOf(false)
        private set

    /** Older ones are on their way. */
    var readsOlder by mutableStateOf(false)
        private set

    private var writing by mutableStateOf(saved.get<String>(DRAFT).orEmpty())

    /** What the person writes. It stays when it could not be sent, and when the app is ended. */
    var draft: String
        get() = writing
        set(value) {
            writing = value
            saved[DRAFT] = value
        }

    private var reading: Job? = null

    /** Reads what is new. What is there stays meanwhile, and when it cannot be read. */
    fun read(talk: Boolean = true) {
        reading?.cancel()
        reading = viewModelScope.launch {
            if (decision.isNotEmpty()) {
                link.point(council, branch, decision).fold({ point = Loaded.Ready(it) }) {
                    point = point.valueOrNull()?.let { old -> Loaded.Ready(old, stale = true) } ?: Loaded.Failed(notDone(it).text(words))
                }
            }
            if (!talk) return@launch
            link.turns(council, branch, decision, null).fold(::take) {
                turns = turns.valueOrNull()?.let { old -> Loaded.Ready(old, stale = true) } ?: Loaded.Failed(notDone(it).text(words))
            }
        }
    }

    fun readOlder() {
        val oldest = turns.valueOrNull()?.firstOrNull() ?: return
        if (!more || readsOlder) return
        readsOlder = true
        viewModelScope.launch {
            link.turns(council, branch, decision, oldest.seq).onSuccess { page ->
                val here = turns.valueOrNull().orEmpty()
                // A newer page took its place meanwhile: these would leave a hole.
                if (here.firstOrNull()?.id == oldest.id) {
                    turns = Loaded.Ready(page.turns + here)
                    more = page.more
                }
            }
            readsOlder = false
        }
    }

    private fun take(page: CouncilTurns) {
        val here = turns.valueOrNull().orEmpty()
        val ids = page.turns.mapTo(HashSet()) { it.id }
        val meets = here.any { it.id in ids }
        if (meets) {
            turns = Loaded.Ready(here.filter { it.id !in ids } + page.turns)
        } else {
            turns = Loaded.Ready(page.turns)
            more = page.more
        }
    }

    private companion object {
        const val DRAFT = "draft"
    }
}

/** One piece of evidence. */
class EvidenceModel(private val council: String, private val branch: String?, private val id: String, private val link: CouncilLink, private val words: Words) : ViewModel() {
    var evidence by mutableStateOf<Loaded<CouncilEvidence>>(Loaded.Loading)
        private set

    fun read() {
        if (evidence !is Loaded.Ready) evidence = Loaded.Loading
        viewModelScope.launch {
            link.evidence(council, branch, id).fold({ evidence = Loaded.Ready(it) }) { if (evidence !is Loaded.Ready) evidence = Loaded.Failed(notDone(it).text(words)) }
        }
    }
}
