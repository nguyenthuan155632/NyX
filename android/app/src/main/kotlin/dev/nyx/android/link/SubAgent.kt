package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** An agent that another one started, with a conversation of its own. The step that started it says how it does. */
@Serializable
data class SubAgent(
    val id: String? = null,
    /** What it was started for: "Read the cart". */
    val name: ShownText,
    /** "Explore". */
    val type: ShownText? = null,
    val model: ShownText? = null,
    val state: State = State.Running,
    /** How many steps it has made. */
    val steps: Int? = null,
    /** Unix seconds. */
    val started: Long? = null,
    val ended: Long? = null,
    /** What it found is the detail of its step. */
    val report: Boolean = false,
) {
    @Serializable
    enum class State {
        @SerialName("running") Running,
        @SerialName("done") Done,
        @SerialName("failed") Failed,
    }
}

/** The subagent that asks, when it is not the agent itself. [item] is the step that started it. */
@Serializable
data class AskedBy(val name: ShownText, val type: ShownText? = null, val item: String? = null)
