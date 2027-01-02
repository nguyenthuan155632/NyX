package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** How much of the limits of their subscription the agents have used, with [Feature.Usage]. */
interface UsageLink {
    /** Takes up to [LONGEST_MS]: the Mac may have to ask elsewhere first. [fresh] is only for when the person wants to see it anew. */
    suspend fun usage(fresh: Boolean): Result<Usage>

    companion object {
        const val LONGEST_MS = 45_000L
    }
}

@Serializable
data class Usage(
    val programs: List<ProgramUsage> = emptyList(),
    /** What the clock of the Mac said when it answered, in Unix seconds. Null from an older one. */
    @Serializable(with = ClockTime::class) val now: Long? = null,
) {
    /** Whether one of the windows is over by [now]. */
    fun hasOver(now: Long): Boolean = programs.any { program -> program.windows.any { it.isOver(now) } }

    /** Without the times that are past by [now]. What is used stays. */
    fun withoutPast(now: Long): Usage = copy(
        programs = programs.map { program -> program.copy(windows = program.windows.map { if (it.isOver(now)) it.copy(resetsAt = null) else it }) },
    )
}

/** That of one agent. There can be an [error] beside [windows]: then they are not the newest. Times are in Unix seconds. */
@Serializable
data class ProgramUsage(
    val program: String,
    val windows: List<UsageWindow> = emptyList(),
    /** Who told the newest of [windows]. */
    val from: String = "",
    @SerialName("seen_at") val seenAt: Long? = null,
    /** One word, as the subscription is called. */
    val plan: ShownText? = null,
    /** Why there are no windows, or no newer ones, as a sentence for the person. */
    val error: ShownText? = null,
) {
    /** An agent said it after its last turn. Nobody asked for it. */
    val isFromStatusLine: Boolean get() = from == STATUS

    companion object {
        const val ACCOUNT = "account"
        const val STATUS = "status"
    }
}

/** So much was used in a window of time, which begins anew after that. */
@Serializable
data class UsageWindow(
    val minutes: Int,
    /** From 0 to 100. */
    @SerialName("used_pct") val usedPct: Int,
    /** Null when nobody said, as of one that has not begun. */
    @SerialName("resets_at") val resetsAt: Long? = null,
    /** The model it is for, when it is not for all of them. */
    val label: ShownText? = null,
    /** Only where this was told before the [ProgramUsage.seenAt] of the program. */
    @SerialName("seen_at") val seenAt: Long? = null,
) {
    /** It has begun anew since, and nobody knows how much of the next one is used. */
    fun isOver(now: Long): Boolean = resetsAt != null && resetsAt <= now
}
