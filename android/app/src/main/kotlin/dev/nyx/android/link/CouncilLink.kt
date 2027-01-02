package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

/** The Councils of the Mac. What nobody looks at is not watched. */
interface CouncilLink {
    /** All there are, the one for which most waits first. */
    val councils: StateFlow<Loaded<List<CouncilEntry>>>

    /** What was done here and has no answer, the oldest first. */
    val taps: StateFlow<List<CouncilTap>>

    /** [branch] is null for the main one, here and below. */
    fun council(council: String, branch: String?): StateFlow<Loaded<CouncilView>>

    /** What was said about [decision], or about none of them when it is empty. [before] is the [CouncilTurn.seq] of the oldest that is there. */
    suspend fun turns(council: String, branch: String?, decision: String, before: Long?): Result<CouncilTurns>

    suspend fun point(council: String, branch: String?, id: String): Result<CouncilPoint>

    suspend fun evidence(council: String, branch: String?, id: String): Result<CouncilEvidence>

    /** [what] is made by [CouncilDo]. */
    suspend fun act(council: String, branch: String?, what: JsonElement): CouncilOutcome

    /** Sends one of the [taps] once more, which the person was asked about. */
    suspend fun again(op: String): CouncilOutcome

    /** The person lets one of the [taps] be. */
    suspend fun letGo(op: String)
}

/** What came of an act. */
sealed interface CouncilOutcome {
    /** [revision] is the wording that it made. */
    data class Done(val revision: String? = null) : CouncilOutcome

    /** The rules of the Council do not allow it, or what it names is not in force any more, and nothing was done. */
    data class Refused(val say: String, val isStale: Boolean = false) : CouncilOutcome

    /** It never got to the Mac. */
    data class NotSent(val why: String) : CouncilOutcome

    /** Nobody knows. It is among the taps now. */
    data class Unheard(val why: String) : CouncilOutcome
}

/** Something that was done here, until an answer came. It is never sent again by itself. */
@Serializable
data class CouncilTap(
    val op: String,
    val council: String,
    val branch: String? = null,
    @SerialName("do") val what: JsonElement,
    /** In milliseconds since 1970. */
    val made: Long,
    val state: State,
) {
    @Serializable
    enum class State {
        /** On its way. */
        @SerialName("sent") Sent,

        /** The link went before an answer came, and the Council was not seen since. */
        @SerialName("lost") Lost,

        /** The Council was seen: it can be sent again if the person wants it. */
        @SerialName("asks") Asks,

        /** It names what is not in force any more. */
        @SerialName("stale") Stale,

        /** It was made more than a day ago. */
        @SerialName("old") Old,
    }

    val canGoAgain: Boolean get() = state == State.Asks || state == State.Old
}
