package dev.nyx.android.link.real

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.Repo
import dev.nyx.android.link.Review
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.Workspace
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonClassDiscriminator
import kotlinx.serialization.json.JsonElement

/** What the Mac sends on its own. The library puts changes together, so each has all there is of its thing. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
internal sealed interface Event {
    @Serializable
    @SerialName("workspace")
    data class Changed(val workspace: Workspace) : Event

    @Serializable
    @SerialName("term")
    data class Term(val pane: Long, val screen: TermScreen) : Event

    /** The pane is not open any more, and why. */
    @Serializable
    @SerialName("term_status")
    data class TermEnded(val pane: Long, val status: TermStatus) : Event

    /** With [reset] nothing that was read before belongs to the conversation. */
    @Serializable
    @SerialName("agent")
    data class Agent(val pane: Long, val view: Conversation, val reset: Boolean = false) : Event

    /** The same of the subagent that the step [item] started. */
    @Serializable
    @SerialName("agent_sub")
    data class SubAgent(val pane: Long, val item: String, val view: Conversation, val reset: Boolean = false) : Event

    @Serializable
    @SerialName("git_repos")
    data class GitRepos(val repos: List<Repo>) : Event

    @Serializable
    @SerialName("git_status")
    data class GitChanged(val repo: String, val status: Loaded<GitStatus>) : Event

    @Serializable
    @SerialName("findings")
    data class Findings(val reviews: Loaded<List<Review>>, val agents: List<AgentTarget> = emptyList()) : Event

    @Serializable
    @SerialName("look")
    class Look(val target: LookTarget, val shot: WireShot) : Event

    /** No picture can be taken now. The Mac goes on trying. */
    @Serializable
    @SerialName("look_failed")
    data class LookFailed(val target: LookTarget, val error: String) : Event

    @Serializable
    @SerialName("note")
    data class Note(val note: PhoneNote) : Event

    @Serializable
    @SerialName("councils")
    data class Councils(val councils: Loaded<List<CouncilEntry>>) : Event

    /** As the Mac wrote it, as the library reads it too. */
    @Serializable
    @SerialName("council")
    data class Council(val council: String, val branch: String? = null, val view: Loaded<JsonElement>) : Event

    @Serializable
    @SerialName("closed")
    data object Closed : Event

    /** Something a newer Mac sends. It is passed over. */
    @Serializable
    @SerialName("unknown")
    data object Unknown : Event
}

/** The newest part of the conversation of an agent. */
@Serializable
internal data class Conversation(
    val status: AgentStatus,
    val items: List<AgentItem> = emptyList(),
    val ask: AgentAsk? = null,
    val info: AgentInfo? = null,
    @SerialName("agents_running") val agentsRunning: Int = 0,
)
