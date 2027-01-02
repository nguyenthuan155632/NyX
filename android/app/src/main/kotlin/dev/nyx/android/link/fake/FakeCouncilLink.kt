package dev.nyx.android.link.fake

import dev.nyx.android.link.ChangedPart
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilOutcome
import dev.nyx.android.link.CouncilPlan
import dev.nyx.android.link.CouncilPoint
import dev.nyx.android.link.CouncilStance
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilTurns
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.EntryNeed
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NyxLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.JsonElement

/** Two Councils that do what they are told, as far as it can be seen on the phone. */
class FakeCouncilLink(private val scope: CoroutineScope, private val link: NyxLink, private val now: () -> Long = System::currentTimeMillis) : CouncilLink {
    enum class Scene(val label: String) {
        None("No Council"),
        Discussing("A Council that does not agree"),
        Approval("A Council with a plan to approve"),
        Built("A Council whose work can land"),
    }

    // None at first, as on most Macs. The menu of the debug build brings them.
    private val views = MutableStateFlow(emptyList<CouncilView>())
    private val turns = MutableStateFlow(SampleCouncil.turns(now()))
    override val taps = MutableStateFlow(emptyList<CouncilTap>())

    private fun <T> shown(read: (List<CouncilView>) -> Loaded<T>): StateFlow<Loaded<T>> {
        fun at(all: List<CouncilView>, state: LinkState) = read(all).let { if (it is Loaded.Ready) it.copy(stale = state !is LinkState.Connected, readAt = now() / 1000) else it }
        return combine(views, link.state, ::at).stateIn(scope, SharingStarted.Eagerly, at(views.value, link.state.value))
    }

    override val councils: StateFlow<Loaded<List<CouncilEntry>>> = shown { all -> Loaded.Ready(all.map { it.entry() }.sortedByDescending { it.need?.waits ?: -1 }) }
    private val each = mutableMapOf<String, StateFlow<Loaded<CouncilView>>>()

    /** What was done, in order. */
    val done = mutableListOf<JsonElement>()

    /** The answer to the next act is lost. */
    var losesNext = false

    /** Why the next is refused. */
    var refusal: CouncilOutcome.Refused? = null

    fun show(scene: Scene) = show(
        *when (scene) {
            Scene.None -> emptyArray()
            Scene.Discussing -> arrayOf(SampleCouncil.discussing, SampleCouncil.second)
            Scene.Approval -> arrayOf(SampleCouncil.approval)
            Scene.Built -> arrayOf(SampleCouncil.built)
        },
    )

    fun show(vararg views: CouncilView) {
        this.views.value = views.toList()
        taps.value = emptyList()
    }

    fun change(council: String = SampleCouncil.ID, to: (CouncilView) -> CouncilView) =
        views.update { all -> all.map { if (it.id == council) to(it).copy(seq = it.seq + 1) else it } }

    override fun council(council: String, branch: String?): StateFlow<Loaded<CouncilView>> = each.getOrPut(council) {
        shown { all -> all.find { it.id == council }?.let { Loaded.Ready(it) } ?: Loaded.Failed("There is no such Council.") }
    }

    private suspend fun <T> read(value: () -> T?): Result<T> {
        delay(FakeLink.CHANGE_MS)
        if (link.state.value !is LinkState.Connected) return Result.failure(IllegalStateException("The Mac is not connected."))
        return value()?.let { Result.success(it) } ?: Result.failure(IllegalStateException("There is nothing with this name."))
    }

    override suspend fun turns(council: String, branch: String?, decision: String, before: Long?): Result<CouncilTurns> = read {
        val here = turns.value.filter { council == SampleCouncil.ID && it.id.substringBefore('.') == decision.ifEmpty { "talk" } && (before == null || it.seq < before) }
        CouncilTurns(here.takeLast(PAGE), here.size > PAGE)
    }

    override suspend fun point(council: String, branch: String?, id: String): Result<CouncilPoint> = read {
        val row = views.value.find { it.id == council }?.row(id) ?: return@read null
        val against = row.sign == "<>" || row.sign == "+"
        CouncilPoint(
            id,
            row.revision,
            row.title,
            row.text.orEmpty(),
            stands = row.word,
            sign = row.sign,
            stances = if (row.sign == "?") emptyList() else listOf(
                CouncilStance(SampleCouncil.CLAUDE, if (against) "object" else "agree", if (against) "Two edits at once ask the person too often" else ""),
                CouncilStance(SampleCouncil.CODEX, "agree", if (against) "Nothing was lost in the run" else "", because = if (against) listOf("e1") else emptyList()),
            ),
        )
    }

    override suspend fun evidence(council: String, branch: String?, id: String): Result<CouncilEvidence> = read { SampleCouncil.evidence.takeIf { it.id == id } }

    override suspend fun act(council: String, branch: String?, what: JsonElement): CouncilOutcome {
        if (link.state.value !is LinkState.Connected) return CouncilOutcome.NotSent("The Mac is not connected, so nothing was sent.")
        delay(FakeLink.CHANGE_MS)
        if (losesNext) {
            losesNext = false
            taps.update { it + CouncilTap("op_${it.size + done.size}", council, branch, what, now(), CouncilTap.State.Asks) }
            return CouncilOutcome.Unheard("Couldn’t tell the Council: the Mac did not answer.")
        }
        refusal?.let { refusal = null; return it }
        done += what
        return CouncilOutcome.Done(carry(council, what))
    }

    override suspend fun again(op: String): CouncilOutcome {
        val tap = taps.value.find { it.op == op } ?: return CouncilOutcome.NotSent("It is not there any more.")
        taps.update { it - tap }
        return act(tap.council, tap.branch, tap.what)
    }

    override suspend fun letGo(op: String) = taps.update { all -> all.filter { it.op != op } }

    /** The wording that came of it, if one did. */
    private fun carry(council: String, what: JsonElement): String? {
        val decision = CouncilDo.part(what, "decision")
        when (CouncilDo.name(what)) {
            "pause" -> change(council) { it.copy(paused = true) }
            "resume" -> change(council) { it.copy(paused = false) }
            "freeze" -> if (decision == null) change(council) { it.copy(frozen = CouncilDo.part(what, "on") == "true") }
            "wakes" -> change(council) { it.copy(wakes = it.wakes.copy(allowed = false)) }
            "reword" -> change(council) { view -> view.reworded(decision, CouncilDo.wording(what).orEmpty()) }
            "rule" -> change(council) { it.ruled(decision, CouncilDo.part(what, "yes") == "true") }
            "approve" -> change(council) { it.copy(phase = "building", needs = emptyList(), plan = it.plan.copy(holds = true), rows = it.rows.map { row -> row.copy(approved = true) }) }
            "say" -> turns.update { all ->
                val about = CouncilDo.part(what, "about") ?: "talk"
                all + CouncilTurn("$about.${all.size + 1}", CouncilTurn.PERSON, kind = "talk", text = CouncilDo.part(what, "text").orEmpty(), at = now(), seq = 100L + all.size)
            }
            else -> change(council) { view -> view.copy(needs = view.needs.filterNot { it.on != null && it.on == decision }) }
        }
        return if (CouncilDo.name(what) == "reword") views.value.find { it.id == council }?.row(decision)?.revision else null
    }

    private fun CouncilView.reworded(decision: String?, text: String): CouncilView {
        val old = row(decision) ?: return this
        val row = SampleCouncil.row(old.id, old.n + 1, old.title, text, old.sign, old.word, old.settled, turns = old.turns)
        return copy(rows = rows.map { if (it.id == row.id) row else it }, needs = needs.map { if (it.on == row.id) it.copy(revision = row.revision) else it })
    }

    private fun CouncilView.ruled(decision: String?, yes: Boolean): CouncilView {
        val all = rows.map { if (it.id == decision) it.copy(sign = if (yes) "+" else "x", word = if (yes) "yours" else "rejected", settled = true) else it }
        val rest = needs.filter { it.on != decision }
        val next = CouncilPlan("plan 3 · 7be2", 3, SampleCouncil.hash("plan 3"))
        if (rest.isNotEmpty()) return copy(rows = all, needs = rest)
        val tally = tally.copy(byYou = tally.byYou + 1, open = 0)
        return copy(phase = "approval", rows = all, plan = next, tally = tally, needs = listOf(SampleCouncil.approve(next, listOf(ChangedPart(decision.orEmpty(), now = row(decision)?.text)), tally)))
    }

    companion object {
        const val PAGE = 20

        fun CouncilView.entry() = CouncilEntry(
            id, seq, title, phase, paused, closed,
            needs.filter { it.urgent }.let { urgent ->
                urgent.maxByOrNull { it.waits.run { agents + tasks + experiments } }?.let { EntryNeed(it.kind, it.on, waits = it.waits.run { agents + tasks + experiments }, of = urgent.size) }
            },
        )
    }
}
