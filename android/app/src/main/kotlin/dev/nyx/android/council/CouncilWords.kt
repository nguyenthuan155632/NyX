package dev.nyx.android.council

import dev.nyx.android.R
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilNeed
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.CouncilWaits
import dev.nyx.android.link.NeedKind
import dev.nyx.android.words.Words
import kotlinx.serialization.json.JsonElement

// The words for what the Mac says with a name.

/** "Discussing · 42 min". One that rests says only that. */
internal fun CouncilView.standing(words: Words): String {
    val state = phaseWord(phase, paused, closed, words)
    return if (budget.minutesUsed > 0 && !closed) words.text(R.string.council_phase_for, state, budget.minutesUsed) else state
}

internal fun phaseWord(phase: String, paused: Boolean, closed: Boolean, words: Words): String = when {
    closed || phase == "closed" -> R.string.council_phase_closed
    paused -> R.string.council_phase_paused
    phase == "forming" -> R.string.council_phase_forming
    phase == "alone" -> R.string.council_phase_alone
    phase == "revealed" -> R.string.council_phase_revealed
    phase == "approval" -> R.string.council_phase_approval
    phase == "building" -> R.string.council_phase_building
    phase == "joining" -> R.string.council_phase_joining
    phase == "review" -> R.string.council_phase_review
    phase == "judging" -> R.string.council_phase_judging
    phase == "result" -> R.string.council_phase_result
    else -> R.string.council_phase_talking
}.let { words.text(it) }

/** "3 agreed, 1 yours, 2 open" */
internal fun CouncilView.sentence(words: Words): String {
    val parts = listOf(
        tally.agreed + tally.withConcern to R.string.council_count_agreed,
        tally.byYou to R.string.council_count_yours,
        tally.toConfirm to R.string.council_count_confirm,
        tally.later to R.string.council_count_later,
        tally.open to R.string.council_count_open,
    ).filter { it.first > 0 }.map { (count, text) -> words.text(text, count) }
    return if (parts.isEmpty()) words.text(R.string.council_no_points) else parts.joinToString(", ")
}

/** "Waiting for this: 2 agents, 3 tasks. Other work goes on." */
internal fun CouncilWaits.sentence(words: Words): String {
    if (isNothing) return words.text(R.string.council_nothing_waits)
    val parts = listOf(
        agents to R.plurals.council_waiting_agents,
        tasks to R.plurals.council_waiting_tasks,
        experiments to R.plurals.council_waiting_experiments,
        points to R.plurals.council_waiting_points,
    ).filter { it.first > 0 }.map { (count, text) -> words.plural(text, count, count) }
    return words.text(R.string.council_waiting, parts.joinToString(", "))
}

/** What is asked of the person, in one line. [title] is that of the point it is about. */
internal fun needLine(kind: String, title: String?, who: String?, words: Words): String {
    fun about(known: Int, unknown: Int) = if (title.isNullOrBlank()) words.text(unknown) else words.text(known, title)
    return when (kind) {
        NeedKind.DECIDE -> title?.takeIf { it.isNotBlank() } ?: words.text(R.string.council_need_decide)
        NeedKind.APPROVE -> words.text(R.string.council_need_approve)
        NeedKind.CONFIRM, NeedKind.SHAKEN -> about(R.string.council_need_confirm_about, R.string.council_need_confirm)
        NeedKind.REOPEN -> about(R.string.council_need_reopen_about, R.string.council_need_reopen)
        NeedKind.RIVAL, NeedKind.SUGGESTION -> about(R.string.council_need_rival_about, R.string.council_need_rival)
        NeedKind.VOUCH -> words.text(R.string.council_need_vouch, who ?: words.text(R.string.council_an_agent))
        NeedKind.QUESTION -> words.text(R.string.council_need_question, who ?: words.text(R.string.council_an_agent))
        NeedKind.LOST -> words.text(R.string.council_need_lost, who ?: words.text(R.string.council_an_agent))
        NeedKind.REVEAL -> words.text(R.string.council_need_reveal)
        NeedKind.JUDGE -> words.text(R.string.council_need_judge)
        NeedKind.JOIN_FAILED -> words.text(R.string.council_need_join_failed)
        NeedKind.LAND -> words.text(R.string.council_need_land)
        NeedKind.TALK_RESTS -> words.text(R.string.council_need_talk)
        "challenge" -> words.text(R.string.council_need_challenge)
        "wakes" -> words.text(R.string.council_need_wakes)
        "join" -> words.text(R.string.council_need_join)
        "commit" -> words.text(R.string.council_need_commit)
        else -> words.text(R.string.council_need_other)
    }
}

internal fun CouncilView.line(need: CouncilNeed, words: Words): String =
    needLine(need.kind, need.question ?: row(need.on)?.title, need.who ?: seat(need.on ?: need.has("seat"))?.name, words)

/** Who said it. */
internal fun CouncilTurn.speaker(words: Words): String = when (from) {
    CouncilTurn.PERSON -> words.text(R.string.council_you)
    CouncilTurn.NYX -> words.text(R.string.council_nyx)
    else -> from
}

/** What a turn is, where that is more than talk. */
internal fun turnKind(kind: String, words: Words): String? = when (kind) {
    "claim" -> R.string.council_turn_claim
    "counter" -> R.string.council_turn_counter
    "question" -> R.string.council_turn_question
    "answer" -> R.string.council_turn_answer
    "evidence" -> R.string.council_turn_evidence
    "proposal" -> R.string.council_turn_proposal
    "concede" -> R.string.council_turn_concede
    "narrow" -> R.string.council_turn_narrow
    else -> null
}?.let { words.text(it) }

/** How an agent stands to a point. */
internal fun stanceWord(say: String, words: Words): String = when (say) {
    "agree" -> words.text(R.string.council_stance_agree)
    "agree_but" -> words.text(R.string.council_stance_agree_but)
    "object" -> words.text(R.string.council_stance_object)
    "abstain" -> words.text(R.string.council_stance_abstain)
    else -> say.replace('_', ' ')
}

/** What was done, for a line that says that nobody knows what came of it. */
internal fun actLine(what: JsonElement, view: CouncilView?, words: Words): String {
    val title = view?.row(CouncilDo.part(what, "decision"))?.title
    fun about(known: Int, unknown: Int) = if (title.isNullOrBlank()) words.text(unknown) else words.text(known, title)
    return when (CouncilDo.name(what)) {
        "rule" -> if (CouncilDo.part(what, "yes") == "false") about(R.string.council_act_reject_about, R.string.council_act_reject)
        else about(R.string.council_act_rule_about, R.string.council_act_rule)
        "approve" -> words.text(R.string.council_act_approve)
        "confirm" -> about(R.string.council_act_confirm_about, R.string.council_act_confirm)
        "pause" -> words.text(R.string.council_act_pause)
        "resume" -> words.text(R.string.council_act_resume)
        "land" -> words.text(R.string.council_act_land)
        "reword" -> words.text(R.string.council_act_reword, CouncilDo.wording(what).orEmpty())
        "say", "whisper" -> words.text(R.string.council_act_say, CouncilDo.part(what, "text").orEmpty())
        "ask_sealed" -> words.text(R.string.council_act_say, CouncilDo.part(what, "question").orEmpty())
        else -> words.text(R.string.council_act_other)
    }
}

/** Acts that bind are held once more when they are sent again. */
internal fun binds(what: JsonElement): Boolean = CouncilDo.name(what) in setOf("rule", "approve", "confirm", "land")

internal fun tapState(state: CouncilTap.State, words: Words): String = when (state) {
    CouncilTap.State.Sent -> R.string.council_tap_sent
    CouncilTap.State.Lost -> R.string.council_tap_lost
    CouncilTap.State.Asks -> R.string.council_tap_asks
    CouncilTap.State.Stale -> R.string.council_tap_stale
    CouncilTap.State.Old -> R.string.council_tap_old
}.let { words.text(it) }

/** The plain half of a revision: 2 of `d3@2#9f2c41`, with the beginning of its hash. */
internal fun revisionWord(revision: String, words: Words): String {
    val n = revision.substringAfter('@', "").substringBefore('#')
    val hash = revision.substringAfter('#', "")
    return if (n.isEmpty()) revision else words.text(R.string.council_revision, n, hash.take(4))
}

/** Whether it is something that was written about [decision], or about none. */
internal fun CouncilTap.isSaidAbout(decision: String?): Boolean =
    CouncilDo.name(what) in setOf("say", "whisper", "ask_sealed") && CouncilDo.part(what, "about") == decision
