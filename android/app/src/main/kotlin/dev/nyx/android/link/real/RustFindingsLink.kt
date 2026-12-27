package dev.nyx.android.link.real

import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.FindingLines
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Review
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** The reviews of a real Mac. */
internal class RustFindingsLink(private val wire: Wire) : FindingsLink {
    private val _reviews = MutableStateFlow<Loaded<List<Review>>>(Loaded.Loading)
    override val reviews: StateFlow<Loaded<List<Review>>> = _reviews.asStateFlow()

    private val _agents = MutableStateFlow(emptyList<AgentTarget>())
    override val agents: StateFlow<List<AgentTarget>> = _agents.asStateFlow()

    private val watched = object : Watched(wire, Request.FindingsWatch, Request.FindingsUnwatch) {
        override fun lost() = _reviews.update { it.old() }

        override fun refused(why: String) {
            _reviews.value = Loaded.Failed(why.sentence())
        }
    }

    init {
        watched.whileRead(_reviews)
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                if (event !is Event.Findings || !watched.hears()) return
                _agents.value = event.agents
                _reviews.value = event.reviews
            }

            override fun up() = watched.up()
            override fun down() = watched.down()
            override fun forget() {
                _agents.value = emptyList()
                _reviews.value = Loaded.Loading
            }
        })
    }

    override suspend fun refresh(): Result<Unit> = wire.act("read the reviews", Request.FindingsRefresh, REFRESH_MS)
        .onSuccess { _reviews.update { it.freshAt(wire.now()) } }

    override suspend fun lines(finding: String): Result<FindingLines> =
        wire.read("read the lines", Request.FindingsLines(finding))

    override suspend fun linesNow(finding: String): Result<FindingLines> =
        wire.read("read the lines", Request.FindingsLinesNow(finding))

    override suspend fun repairDiff(finding: String): Result<FileDiff> =
        wire.read("read the repair", Request.FindingsRepairDiff(finding))

    override suspend fun acknowledge(finding: String) =
        wire.act("acknowledge the finding", Request.FindingsAcknowledge(finding))

    override suspend fun dismiss(finding: String) = wire.act("dismiss the finding", Request.FindingsDismiss(finding))

    override suspend fun reopen(finding: String) = wire.act("open the finding again", Request.FindingsReopen(finding))

    override suspend fun repairText(findings: List<String>): Result<String> =
        wire.read("read the request", Request.FindingsRepairText(findings))

    override suspend fun askRepair(findings: List<String>, pane: Long?, note: String?) =
        wire.act("ask for a repair", Request.FindingsAskRepair(findings, pane, note))

    override suspend fun askReview(pane: Long?, note: String?) =
        wire.act("ask for a review", Request.FindingsAskReview(pane, note))

    override suspend fun reviewAgain(finding: String) =
        wire.act("ask the reviewer", Request.FindingsReviewAgain(finding))

    override suspend fun continueReview(review: String) =
        wire.act("go on with the review", Request.FindingsContinueReview(review))

    private companion object {
        const val REFRESH_MS = 60_000L
    }
}
