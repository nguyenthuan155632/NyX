package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import kotlinx.serialization.json.Json

/** A snapshot of everything open in NyX on the Mac. The JSON uses the property names as they are here. */
@Serializable
data class Workspace(
    val windows: List<Window>,
    /** The panes that [withoutEditors] has left out. */
    @Transient val editors: Set<Long> = emptySet(),
)

@Serializable
data class Window(val id: Long, val number: Int, val tabs: List<Tab>)

@Serializable
data class Tab(
    val id: Long,
    val title: ShownText,
    val folder: ShownText?,
    val branch: String?,
    val layout: Layout,
    val panes: List<Pane>,
    /** The person gave it its name. Otherwise it makes its [title] itself. */
    val named: Boolean = false,
)

/** The split tree of a tab. */
@Serializable
sealed interface Layout {
    @Serializable
    @SerialName("pane")
    data class Leaf(val pane: Long) : Layout

    /**
     * [vertical] means the divider is vertical: [first] is left of [second]. Otherwise it is above.
     * [ratio] is the share of [first], from 0 to 1.
     */
    @Serializable
    @SerialName("split")
    data class Split(
        val vertical: Boolean,
        val ratio: Float,
        val first: Layout,
        val second: Layout,
    ) : Layout
}

@Serializable
data class Pane(
    val id: Long,
    val name: ShownText,
    val kind: Kind,
    val state: State,
    /** For example "pnpm dev" or "all passed". */
    val detail: ShownText? = null,
    /** Unix seconds when the state began. */
    val since: Long? = null,
    /** What a waiting agent asks, when known. */
    val question: ShownText? = null,
    /** The same in detail, when the Mac knows more than the words. */
    val ask: AgentAsk? = null,
    /** Of an agent, the model and how full its context is. */
    val info: AgentInfo? = null,
    /** It waits for something that only its terminal can take. The link finds that out, see [withDialogs]. */
    @Transient val hasDialog: Boolean = false,
) {
    @Serializable
    enum class Kind { Shell, Command, Agent, Web, Editor }

    @Serializable
    enum class State { Idle, Running, Working, Waiting, Finished, Failed }

    /** The person keeps it on the Mac: it says how the pane is, and refuses everything else. */
    val isKept: Boolean get() = detail == KEPT

    companion object {
        /** What the Mac says of such a pane, see "What leaves the Mac" in docs/agents.md. */
        const val KEPT = "Kept on the Mac"
    }
}

/** Reads and writes [Workspace]. A newer Mac may send fields this app does not know yet. */
val WorkspaceJson = Json {
    ignoreUnknownKeys = true
    serializersModule = NewerItems
    classDiscriminator = "type"
}

fun Workspace?.panes(): List<Pane> = this?.windows.orEmpty().flatMap { it.tabs }.flatMap { it.panes }

fun Workspace?.pane(id: Long): Pane? = panes().find { it.id == id }
