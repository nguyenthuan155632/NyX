package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** The reviews on the Mac. A failure carries words for the person. */
interface FindingsLink {
    /** The newest review first. */
    val reviews: StateFlow<Loaded<List<Review>>>

    suspend fun refresh(): Result<Unit>

    /** The lines the finding is tied to; those of the review when it is stale. */
    suspend fun lines(finding: String): Result<FindingLines>

    /** What stands at the place of a stale finding now. */
    suspend fun linesNow(finding: String): Result<FindingLines>

    /** What a repair changed. */
    suspend fun repairDiff(finding: String): Result<FileDiff>

    suspend fun acknowledge(finding: String): Result<Unit>

    suspend fun dismiss(finding: String): Result<Unit>

    suspend fun reopen(finding: String): Result<Unit>

    /** Who can take a request, the best choice first. */
    val agents: StateFlow<List<AgentTarget>>

    /** The request to repair [findings], as the agent gets it. */
    suspend fun repairText(findings: List<String>): Result<String>

    /** Sends that request with the person's [note] to the agent in [pane], or to a new one when it is null. */
    suspend fun askRepair(findings: List<String>, pane: Long?, note: String?): Result<Unit>

    /** Asks for a review of the changes. */
    suspend fun askReview(pane: Long?, note: String?): Result<Unit>

    /** Has the reviewer look at the lines of a stale finding again. */
    suspend fun reviewAgain(finding: String): Result<Unit>

    /** Goes on with a review that stopped early. */
    suspend fun continueReview(review: String): Result<Unit>
}
