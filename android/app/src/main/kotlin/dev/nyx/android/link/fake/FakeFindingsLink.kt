package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Status
import dev.nyx.android.link.FindingLines
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Review
import dev.nyx.android.link.valueOrNull
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * The reviews of a Mac that is not there. What the person says is kept, an agent that is asked repairs a finding
 * after a while, and a review that is asked for runs and comes back with its findings.
 */
class FakeFindingsLink(
    private val scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : FindingsLink {
    private val _reviews = MutableStateFlow<Loaded<List<Review>>>(Loaded.Loading)
    override val reviews: StateFlow<Loaded<List<Review>>> = _reviews.asStateFlow()

    enum class Scene(val label: String) {
        Findings("Findings, left to repair"),
        Repaired("Findings, repaired"),
        Running("Findings, a review is running"),
        Stopped("Findings, the review stopped"),
        None("Findings, no review yet"),
        Failed("Findings, could not be read"),
    }

    init {
        scope.launch {
            delay(READ_MS)
            if (_reviews.value == Loaded.Loading) show(Scene.Findings)
        }
    }

    fun show(scene: Scene) {
        _reviews.value = when (scene) {
            Scene.Findings -> ready(SampleFindings.reviews(now()))
            Scene.Repaired -> ready(SampleFindings.repaired(now()))
            Scene.Running -> ready(SampleFindings.running(now()))
            Scene.Stopped -> ready(SampleFindings.stopped(now()))
            Scene.None -> ready(emptyList())
            Scene.Failed -> Loaded.Failed("NyX on the Mac did not answer.")
        }
    }

    private fun ready(reviews: List<Review>) = Loaded.Ready(reviews, readAt = now())

    override suspend fun refresh(): Result<Unit> {
        delay(READ_MS)
        if (_reviews.value is Loaded.Ready) edit { it } else show(Scene.Findings)
        return Result.success(Unit)
    }

    override suspend fun lines(finding: String): Result<FindingLines> = read(finding, SampleFindings::lines)

    override suspend fun linesNow(finding: String): Result<FindingLines> = read(finding, SampleFindings::linesNow)

    override suspend fun repairDiff(finding: String): Result<FileDiff> = read(finding, SampleFindings::repairDiff)

    private suspend fun <T : Any> read(id: String, what: (Finding) -> T?): Result<T> {
        delay(LINES_MS)
        return find(id)?.let(what)?.let { Result.success(it) }
            ?: Result.failure(NoSuchElementException("The Mac no longer has these lines."))
    }

    override suspend fun acknowledge(finding: String) = say(finding, Status.Acknowledged)

    override suspend fun dismiss(finding: String) = say(finding, Status.Dismissed)

    override suspend fun reopen(finding: String) = say(finding, Status.Open)

    private suspend fun say(id: String, status: Status): Result<Unit> {
        delay(CHANGE_MS)
        change(id) { it.copy(status = status, assignee = null, repair = null, check = null) }
        return Result.success(Unit)
    }

    override val agents = MutableStateFlow(SampleFindings.agents)

    override suspend fun repairText(findings: List<String>): Result<String> {
        val noun = if (findings.size == 1) "finding" else "findings"
        val text = findings.mapNotNull(::find).joinToString("\n\n", "# Repair ${findings.size} $noun\n\n") {
            "## ${it.title}\n\n- Severity: ${it.severity.name.lowercase()}\n- Place: ${it.path}:${it.start}-${it.end}" +
                "\n\n> ${it.text}"
        }
        return Result.success(text)
    }

    override suspend fun askRepair(findings: List<String>, pane: Long?, note: String?): Result<Unit> {
        val agent = agents.value.find { it.pane == pane } ?: return Result.failure(gone())
        val name = if (agent.pane == null) "claude" else agent.name
        delay(CHANGE_MS)
        scope.launch {
            for (id in findings) change(id) { it.copy(status = Status.Assigned, assignee = name) }
            delay(REPAIR_MS)
            for (id in findings) {
                change(id) { if (it.status == Status.Assigned) SampleFindings.repaired(it, name, now()) else it }
            }
        }
        return Result.success(Unit)
    }

    override suspend fun askReview(pane: Long?, note: String?): Result<Unit> {
        if (agents.value.none { it.pane == pane }) return Result.failure(gone())
        delay(CHANGE_MS)
        show(Scene.Running)
        finishLater()
        return Result.success(Unit)
    }

    override suspend fun continueReview(review: String): Result<Unit> {
        delay(CHANGE_MS)
        edit { reviews -> reviews.map { if (it.id == review) it.copy(state = Review.State.Running) else it } }
        finishLater()
        return Result.success(Unit)
    }

    private fun finishLater() = scope.launch {
        delay(REVIEW_MS)
        show(Scene.Findings)
    }

    override suspend fun reviewAgain(finding: String): Result<Unit> {
        delay(CHANGE_MS)
        scope.launch {
            delay(REVIEW_MS)
            change(finding) { it.copy(stale = false, start = 61, end = 62) }
        }
        return Result.success(Unit)
    }

    private fun gone() = NoSuchElementException("That agent is no longer there.")

    private fun find(id: String): Finding? =
        _reviews.value.valueOrNull().orEmpty().flatMap { it.findings }.find { it.id == id }

    private fun change(id: String, edit: (Finding) -> Finding) = edit { reviews ->
        reviews.map { review -> review.copy(findings = review.findings.map { if (it.id == id) edit(it) else it }) }
    }

    private fun edit(edit: (List<Review>) -> List<Review>) =
        _reviews.update { old -> ready(edit(old.valueOrNull().orEmpty())) }

    companion object {
        const val READ_MS = 500L
        const val LINES_MS = 150L
        const val CHANGE_MS = 150L
        const val REPAIR_MS = 6_000L
        const val REVIEW_MS = 5_000L
    }
}
