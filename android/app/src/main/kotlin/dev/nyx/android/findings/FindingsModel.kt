package dev.nyx.android.findings

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.R
import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.FindingLines
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Once
import dev.nyx.android.link.Review
import dev.nyx.android.link.Shown
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Phrase
import dev.nyx.android.words.notDone
import dev.nyx.android.words.notSent
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** What the findings show and what the person has begun there. It outlives a turn of the phone. */
class FindingsModel(private val link: FindingsLink, private val saved: SavedStateHandle? = null) : ViewModel() {
    val shown = Shown()
    private val once = Once(viewModelScope)

    var reviews by mutableStateOf(link.reviews.value)
        private set
    private val all: List<Review> get() = reviews.valueOrNull().orEmpty()

    var filter by mutableStateOf<Standing?>(null)

    /** The findings in the order of the list, which Next and "1 of 5" follow. */
    val listed: List<Finding> get() = all.flatMap { it.sorted() }

    private var openId by mutableStateOf(saved?.get<String>(OPEN))
    val open: Finding? get() = listed.find { it.id == openId }

    var lines by mutableStateOf<Loaded<FindingLines>>(Loaded.Loading)
        private set

    /** Of a stale finding: whether [lines] are those of now, not those of the review. */
    var now by mutableStateOf(false)
        private set

    /** What the repair of the open finding changed. Null when the Mac does not have it. */
    var repair by mutableStateOf<FileDiff?>(null)
        private set
    var showsRepair by mutableStateOf(false)
        private set
    private var readingRepair: Job? = null

    /** The stopped reviews whose findings the person asked to see. */
    var seen by mutableStateOf(emptySet<String>())
        private set

    var asking by mutableStateOf<Asking?>(null)
        private set
    var note by mutableStateOf<Phrase?>(null)

    /** The lines that were read, to have them while the Mac is away. The Boolean is [now]. */
    private val kept = mutableMapOf<Pair<String, Boolean>, FindingLines>()
    private var reading: Job? = null

    /** A question to an agent that is being put together. */
    data class Asking(val finding: Finding?, val agents: List<AgentTarget>, val text: String?, val note: String = "") {
        /** What it is about. */
        val key: String get() = finding?.id ?: "review"
    }

    /** What was written for an agent and did not get there, by [Asking.key]. */
    private val notes = mutableMapOf<String, String>()

    /** Behind what is kept already: neither was sent. */
    private fun keep(key: String, note: String) {
        notes[key] = listOfNotNull(notes[key], note).filter { it.isNotBlank() }.distinct().joinToString("\n")
    }

    private fun Asking.withNote() = copy(note = notes[key].orEmpty())

    init {
        // It was open when the system ended the app.
        open?.let(::read)
        viewModelScope.launch {
            shown.read(link.reviews) { new ->
                val before = open
                reviews = new
                val after = open
                // The lines stay as they are while only the words about them change.
                if (after != null && after.linesKey != before?.linesKey) read(after)
            }
        }
    }

    init {
        // One may close, or another begin, while the sheet is open.
        viewModelScope.launch { shown.read(link.agents) { agents -> asking = asking?.copy(agents = agents) } }
    }

    /** What decides which lines are shown. */
    private val Finding.linesKey get() = listOf(path, start, end, stale, repair)

    /** The findings of one file that something has to be done about and whose lines are in its diff. */
    fun at(repo: String?, path: String): List<Finding> = all
        .filter { it.repo != null && it.repo == repo }
        .flatMap { it.sorted() }
        .filter { it.path == path && it.isLeft && !it.stale }

    fun open(finding: Finding) {
        if (finding.id == openId) return
        openId = finding.id
        saved?.set(OPEN, finding.id)
        read(finding)
    }

    fun close() {
        reading?.cancel()
        openId = null
        saved?.set(OPEN, null)
        forgetRepair()
    }

    private fun read(finding: Finding, ofNow: Boolean = false) {
        now = ofNow
        readRepair(finding)
        lines = Loaded.Loading
        reading?.cancel()
        reading = viewModelScope.launch {
            val key = finding.id to ofNow
            (if (ofNow) link.linesNow(finding.id) else link.lines(finding.id))
                .onSuccess {
                    kept[key] = it
                    lines = Loaded.Ready(it)
                }
                .onFailure { failure ->
                    lines = kept[key]?.let { Loaded.Ready(it) } ?: Loaded.Failed(failure.message.orEmpty())
                }
        }
    }

    /** Between the lines of the review and those of now. */
    fun turn() {
        open?.let { read(it, ofNow = !now) }
    }

    /** Not every Mac can tell what a repair changed, so it is offered only once it is there. */
    private fun readRepair(finding: Finding) {
        forgetRepair()
        if (finding.standing != Standing.Repaired) return
        readingRepair = viewModelScope.launch { repair = link.repairDiff(finding.id).getOrNull() }
    }

    private fun forgetRepair() {
        readingRepair?.cancel()
        repair = null
        showsRepair = false
    }

    fun showRepair() {
        showsRepair = repair != null
    }

    fun hideRepair() {
        showsRepair = false
    }

    fun see(review: Review) {
        seen = seen + review.id
    }

    fun refresh() = act("refresh") { link.refresh() }

    fun acknowledge(finding: Finding) = act(finding.id, failed = ::notMarked) { link.acknowledge(finding.id) }

    fun dismiss(finding: Finding) = act(finding.id, failed = ::notMarked) { link.dismiss(finding.id) }

    fun reopen(finding: Finding) = act(finding.id, failed = ::notMarked) { link.reopen(finding.id) }

    fun reviewAgain(finding: Finding) = act(finding.id, { it.text(R.string.finding_looks_again, finding.reviewer) }, ::notSent) {
        link.reviewAgain(finding.id)
    }

    fun continueReview(review: Review) = act(review.id, failed = ::notSent) { link.continueReview(review.id) }

    fun askRepair(finding: Finding) {
        asking = Asking(finding, link.agents.value, null).withNote()
        viewModelScope.launch {
            val text = link.repairText(listOf(finding.id)).getOrNull()
            asking?.let { if (it.finding?.id == finding.id) asking = it.copy(text = text) }
        }
    }

    fun askReview() {
        asking = Asking(null, link.agents.value, null).withNote()
    }

    fun stopAsking() {
        asking = null
    }

    fun send(asked: Asking, agent: AgentTarget, note: String) {
        val words = note.trim().ifEmpty { null }
        val said = Phrase {
            if (agent.pane == null) it.text(R.string.sent_to_new) else it.text(R.string.sent_to, agent.name)
        }
        val begun = act(asked.key, said, ::notSent) {
            notes -= asked.key
            val sent = if (asked.finding == null) {
                link.askReview(agent.pane, words)
            } else {
                link.askRepair(listOf(asked.finding.id), agent.pane, words)
            }
            sent.onFailure { keep(asked.key, note) }
        }
        if (begun) return
        // The one before has no answer yet, and this may be another text.
        keep(asked.key, note)
        this.note = Phrase { it.text(R.string.ask_busy) }
    }

    /** [about] is what is changed: a second tap on it is not for something else. */
    private fun act(about: String, done: Phrase? = null, failed: (Throwable) -> Phrase = ::notDone, what: suspend () -> Result<Unit>): Boolean = once.run(about) {
        what()
            .onSuccess { if (done != null) note = done }
            .onFailure { note = failed(it) }
    }

    private fun notMarked(error: Throwable) = notDone(error, R.string.link_may_be_done)

    private companion object {
        const val OPEN = "open"
    }
}
