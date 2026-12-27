package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** What an agent runs with, as far as the Mac knows it. All of it is shown as it comes, and what is not known is null. */
@Serializable
data class AgentInfo(
    /** As a person calls it: "Opus 5.6". */
    val model: ShownText? = null,
    /** How hard it thinks, in the word of the agent: "high". */
    val effort: ShownText? = null,
    /** How full its context is, from 0 to 100. */
    @SerialName("context_pct") val contextPct: Int? = null,
    /** What the session cost so far: "$0.32". */
    val cost: ShownText? = null,
    /** What it may do unasked: "default", "plan", "bypass permissions". */
    val mode: ShownText? = null,
    val cwd: ShownText? = null,
    val branch: ShownText? = null,
)
