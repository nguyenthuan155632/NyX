package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.Serializable

/** One review by one agent or several. */
@Serializable
data class Review(
    val id: String,
    /** For example "Review of fix/login-timeout". */
    val title: String,
    /** What is reviewed, for example a branch. */
    val subject: String,
    /** The id of its [Repo], when that is open in a tab. */
    val repo: String? = null,
    val reviewers: List<String>,
    val state: State = State.Finished,
    /** Unix seconds of the last thing that came in. */
    val at: Long,
    val filesRead: Int? = null,
    val files: Int? = null,
    val findings: List<Finding> = emptyList(),
) {
    /** [Stopped] is a review that ended before it had read everything. */
    @Serializable
    enum class State { Running, Finished, Stopped }
}

/** An issue a reviewer found, tied to the lines [start] to [end] of one side of a diff. */
@Serializable
data class Finding(
    val id: String,
    val reviewer: String,
    val severity: Severity,
    val title: ShownText,
    val text: ShownText,
    val path: String,
    val start: Int,
    val end: Int,
    val side: Side = Side.New,
    val status: Status = Status.Open,
    /** Who has it, when it is assigned. */
    val assignee: String? = null,
    /** The lines are no longer what was reviewed. */
    val stale: Boolean = false,
    /** What was said with [Status.Resolved]. */
    val repair: Repair? = null,
    /** What came of looking again after a repair. Null while nobody did. */
    val check: Check? = null,
) {
    @Serializable
    enum class Severity { Critical, High, Medium, Low }

    @Serializable
    enum class Side { Old, New }

    /** Acknowledged and Dismissed are the person's to say; Resolved is what somebody says who changed the code. */
    @Serializable
    enum class Status { Open, Acknowledged, Assigned, Dismissed, Resolved }

    @Serializable
    data class Repair(val by: String, val at: Long, val note: String? = null)

    @Serializable
    data class Check(val passed: Boolean, val by: String, val note: String? = null)
}

/** The lines a finding is tied to and a few around them. [stale] means they are shown as they were reviewed. */
@Serializable
data class FindingLines(val hunk: Hunk, val stale: Boolean = false)

/** Who can take a request: a pane that runs an agent, or a new agent when [pane] is null. */
@Serializable
data class AgentTarget(
    val pane: Long?,
    val name: String,
    /** For example "In api-server, knows this change". */
    val note: String,
)
