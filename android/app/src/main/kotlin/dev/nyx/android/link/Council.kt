package dev.nyx.android.link

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

// A Council as the Mac tells of it. What is empty, null or false is left out there, so everything has a value here.

/** A Council in the list. */
@Serializable
data class CouncilEntry(
    val id: String,
    val seq: Long = 0,
    val title: String = "",
    val phase: String = "",
    val paused: Boolean = false,
    val closed: Boolean = false,
    /** What waits for the person first, if something does. */
    val need: EntryNeed? = null,
)

/** [kind] is one of [NeedKind]. [waits] is how much waits for this one, and [of] how many such there are. */
@Serializable
data class EntryNeed(@SerialName("is") val kind: String, val on: String? = null, val branch: String? = null, val waits: Int = 0, val of: Int = 1)

/** One Council, or one of its branches, without the long texts. */
@Serializable
data class CouncilView(
    val id: String,
    val seq: Long = 0,
    val branch: String = MAIN,
    val title: String = "",
    val phase: String = "",
    val paused: Boolean = false,
    val frozen: Boolean = false,
    val closed: Boolean = false,
    val seats: List<CouncilSeat> = emptyList(),
    val rows: List<CouncilRow> = emptyList(),
    /** How many points there are. [rows] can have fewer. */
    val of: Int = 0,
    val needs: List<CouncilNeed> = emptyList(),
    val tasks: List<CouncilTask> = emptyList(),
    val branches: List<CouncilBranch> = emptyList(),
    val plan: CouncilPlan = CouncilPlan(),
    val tally: CouncilTally = CouncilTally(),
    val budget: CouncilBudget = CouncilBudget(),
    val wakes: CouncilWakes = CouncilWakes(),
    val joined: CouncilJoined? = null,
    val landed: JsonElement? = null,
    /** Turns that are about no point. */
    val talk: Int = 0,
    @SerialName("may_land") val mayLand: Boolean = false,
    /** What of the above is not whole, as it would have been too large. */
    val cut: List<String> = emptyList(),
) {
    fun seat(id: String?): CouncilSeat? = seats.find { it.id == id }
    fun row(id: String?): CouncilRow? = rows.find { it.id == id }

    /** The branch for a request: the main one is not named. */
    val inBranch: String? get() = branch.takeIf { it != MAIN }

    companion object {
        const val MAIN = "main"
    }
}

/** [state] is invited, present, gone or left. */
@Serializable
data class CouncilSeat(val id: String, val name: String = "", val state: String = "", val task: String? = null, val does: String? = null) {
    val isGone: Boolean get() = state == "gone" || state == "left"
}

/** A point and the wording of it that is in force. */
@Serializable
data class CouncilRow(
    val id: String,
    /** As it is shown: `d3@2#9f2c41`. */
    val revision: String = "",
    /** As it is named in an act. Null while there is no wording. */
    val hash: String? = null,
    val title: String = "",
    /** The beginning of the wording, or null where there was no room for it. */
    val text: String? = null,
    /** How both stand to it, as `design/council` draws it: `=`, `<>`, `+`. */
    val sign: String = "",
    val word: String = "",
    val settled: Boolean = false,
    val approved: Boolean = false,
    val turns: Int = 0,
) {
    /** The number in [revision]. */
    val n: Int get() = revision.substringAfter('@', "").substringBefore('#').toIntOrNull() ?: 0
}

/** [state] is open, ready, running, done, joined or dropped. One that is [held] waits for an approval. */
@Serializable
data class CouncilTask(val id: String, val title: String = "", val owner: String? = null, val state: String = "", val held: Boolean = false)

@Serializable
data class CouncilBranch(val id: String, val name: String = "", val from: String? = null)

/** [name] is `plan 3 · 7be2`. An approval names the whole [hash]. */
@Serializable
data class CouncilPlan(val name: String = "", val n: Int = 0, val hash: String = "", val holds: Boolean = false)

@Serializable
data class CouncilTally(
    val agreed: Int = 0,
    @SerialName("with_concern") val withConcern: Int = 0,
    @SerialName("by_you") val byYou: Int = 0,
    @SerialName("over_an_objection") val overAnObjection: Int = 0,
    @SerialName("to_confirm") val toConfirm: Int = 0,
    val later: Int = 0,
    val open: Int = 0,
)

@Serializable
data class CouncilBudget(@SerialName("minutes_used") val minutesUsed: Int = 0, val minutes: Int = 0, @SerialName("used_up") val usedUp: Boolean = false)

/** Whether NyX may wake the agents by itself, and how often it still may. */
@Serializable
data class CouncilWakes(val allowed: Boolean = false, val left: Int = 0, val limit: Int = 0)

/** The work of both, joined and ready to land on [target]. */
@Serializable
data class CouncilJoined(val commit: String, val target: String = "", val tip: String = "", val passed: Boolean? = null)

object NeedKind {
    const val DECIDE = "decide"
    const val APPROVE = "approve"
    const val VOUCH = "vouch"
    const val QUESTION = "question"
    const val LOST = "lost"
    const val CONFIRM = "confirm"
    const val SHAKEN = "shaken"
    const val REOPEN = "reopen"
    const val REVEAL = "reveal"
    const val JUDGE = "judge"
    const val RIVAL = "rival"
    const val SUGGESTION = "suggestion"
    const val LAND = "land"
    const val TALK_RESTS = "talk_rests"
    const val JOIN_FAILED = "join_failed"
}

/** Something that waits for the person, with all that has to be seen to answer. */
@Serializable
data class CouncilNeed(
    /** A word, or a map from the word to what it is about. Read it by [kind], [on] and [has]. */
    @SerialName("is") val about: JsonElement = JsonNull,
    val urgent: Boolean = false,
    val question: String? = null,
    val revision: String? = null,
    val hash: String? = null,
    val agreed: List<AgreedPoint> = emptyList(),
    val positions: List<CouncilPosition> = emptyList(),
    /** What can be done beside deciding, as `better_evidence`. */
    val ways: List<JsonElement> = emptyList(),
    val waits: CouncilWaits = CouncilWaits(),
    val name: String? = null,
    val changed: List<ChangedPart> = emptyList(),
    val objections: List<CouncilObjection> = emptyList(),
    val commands: List<String> = emptyList(),
    val who: String? = null,
    val text: String? = null,
    val why: String? = null,
    val cut: List<String> = emptyList(),
) {
    val kind: String get() = when (about) {
        is JsonPrimitive -> about.contentOrNull.orEmpty()
        is JsonObject -> about.keys.firstOrNull().orEmpty()
        else -> ""
    }
    private val with: JsonElement? get() = (about as? JsonObject)?.values?.firstOrNull()

    /** The one thing it is about: a point, a seat, an envelope. */
    val on: String? get() = (with as? JsonPrimitive)?.contentOrNull

    /** A part of what it is about, when that has several. */
    fun has(part: String): String? = ((with as? JsonObject)?.get(part) as? JsonPrimitive)?.contentOrNull

    fun offers(way: String): Boolean = ways.any { (it as? JsonPrimitive)?.contentOrNull == way }
}

@Serializable
data class AgreedPoint(val id: String, val text: String = "")

/** What one of them holds. */
@Serializable
data class CouncilPosition(
    val who: String = "",
    val seat: String = "",
    val text: String = "",
    val evidence: String? = null,
    @SerialName("would_change_if") val wouldChangeIf: String? = null,
    @SerialName("if_wrong") val ifWrong: String? = null,
    /** Whether the other said that this is what it means: `confirmed` or `not fair`. */
    val fair: String? = null,
)

/** What does not go on before something is decided. */
@Serializable
data class CouncilWaits(val agents: Int = 0, val tasks: Int = 0, val experiments: Int = 0, val points: Int = 0) {
    val isNothing: Boolean get() = agents + tasks + experiments + points == 0
}

@Serializable
data class ChangedPart(val part: String, val was: String? = null, val now: String? = null, val title: String? = null)

@Serializable
data class CouncilObjection(val decision: String = "", val who: String = "", val why: String = "")

/** A page of what was said about a point, the newest last. */
@Serializable
data class CouncilTurns(val turns: List<CouncilTurn> = emptyList(), val more: Boolean = false)

/** [from] is the name of an agent, or [PERSON] or [NYX]. */
@Serializable
data class CouncilTurn(
    val id: String,
    val from: String = "",
    val to: String? = null,
    val kind: String = "",
    val re: String? = null,
    val cites: List<String> = emptyList(),
    val text: String = "",
    /** It was said because the person asked for it. */
    val guided: Boolean = false,
    /** In milliseconds since 1970. */
    val at: Long = 0,
    /** The turns before this one are asked for by it. */
    val seq: Long = 0,
) {
    companion object {
        const val PERSON = "person"
        const val NYX = "nyx"
    }
}

/** A point with all of its wording. */
@Serializable
data class CouncilPoint(
    val id: String,
    val revision: String = "",
    val title: String = "",
    val text: String = "",
    /** How it is known that it was done. */
    val met: String? = null,
    val stands: String = "",
    val sign: String = "",
    val stances: List<CouncilStance> = emptyList(),
    val ruled: CouncilRuling? = null,
    val confirm: String? = null,
    val shaken: String? = null,
    val reopened: String? = null,
    val later: Boolean = false,
    val rivals: List<RivalWording> = emptyList(),
    val frozen: Boolean = false,
)

@Serializable
data class CouncilStance(
    val who: String = "",
    val say: String = "",
    val why: String = "",
    val concern: String? = null,
    val because: List<String> = emptyList(),
)

@Serializable
data class CouncilRuling(val yes: Boolean = false, val why: String? = null)

@Serializable
data class RivalWording(val branch: String = "", val text: String = "")

/** What an agent, or the person, shows for a point. */
@Serializable
data class CouncilEvidence(
    val id: String,
    val title: String = "",
    val shows: String = "",
    val from: String = "",
    val about: List<String> = emptyList(),
    /** `by_nyx` when NyX saw it happen. */
    val seen: String = "",
    val command: List<String> = emptyList(),
    val head: String = "",
    val cut: Boolean = false,
    val bytes: Long? = null,
    val partial: Boolean = false,
) {
    val isSeen: Boolean get() = seen == "by_nyx"
}
