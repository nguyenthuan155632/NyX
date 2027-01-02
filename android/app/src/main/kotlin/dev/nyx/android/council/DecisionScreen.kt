package dev.nyx.android.council

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.HoldButton
import dev.nyx.android.design.HoldWords
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Position
import dev.nyx.android.design.PositionPair
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.described
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilNeed
import dev.nyx.android.link.CouncilPoint
import dev.nyx.android.link.CouncilPosition
import dev.nyx.android.link.CouncilRow
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NeedKind
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.settings.SettingsColumn
import dev.nyx.android.words.rememberWords
import kotlinx.serialization.json.JsonElement

class DecisionView(
    val around: Around,
    val council: Loaded<CouncilView>,
    val decision: String,
    val point: Loaded<CouncilPoint>,
    /** The wording that the person had before their eyes. Nothing can be decided about another. */
    val looked: String?,
    val taps: List<CouncilTap>,
    val busy: Boolean,
    val said: String?,
)

class DecisionActions(
    val act: (JsonElement) -> Unit,
    /** Words of one of them, or of the person, take the place of those in force. */
    val reword: (CouncilRow, String) -> Unit,
    /** To write other words, beginning with these. */
    val ownWords: (String) -> Unit,
    val reject: () -> Unit,
    val reopen: () -> Unit,
    /** The person has read what is there now. */
    val lookedAt: (String) -> Unit,
    val readAgain: () -> Unit,
    val openTalk: () -> Unit,
    val openEvidence: (String) -> Unit,
    val taps: TapActions,
    val hush: () -> Unit,
)

/** One point with all there is to know to decide it, and under that the button for exactly the words that stand there. */
@Composable
fun DecisionScreen(view: DecisionView, actions: DecisionActions) {
    val title = (view.council.valueOrNull()?.needs?.find { it.on == view.decision }).let { stringResource(if (it?.urgent == true) R.string.council_needs_you else R.string.council_point) }
    CouncilFrame(title, view.around, view.council, view.said, actions.hush) { council ->
        val row = council.row(view.decision)
        if (row == null) {
            EmptyState(Glyphs.Agents, stringResource(R.string.council_no_point), stringResource(R.string.council_no_point_text), tone = Tone.Quiet, bottom = view.around.bottom)
        } else {
            Point(view, council, row, council.needs.find { it.on == row.id && it.kind in DECIDES }, actions)
        }
    }
}

private val DECIDES = setOf(NeedKind.DECIDE, NeedKind.CONFIRM, NeedKind.SHAKEN)

@Composable
private fun Point(view: DecisionView, council: CouncilView, row: CouncilRow, need: CouncilNeed?, actions: DecisionActions) = SettingsColumn(view.around.bottom, 16.dp) {
    val words = rememberWords()
    Column(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(4.dp)) {
        Text(row.title, Modifier.semantics { heading() }, style = NyxType.question)
        Text(row.word, style = NyxType.statusStrong, color = if (row.settled) Nyx.colors.muted else Nyx.colors.accent)
    }
    view.taps.forEach { TapCard(it, council, view.around.online, view.busy, actions.taps) }
    val changed = view.looked != null && view.looked != row.revision
    if (changed) Banner(stringResource(R.string.council_wording_changed), Glyphs.Info, Tone.Working, action = stringResource(R.string.council_have_read), onAction = { actions.lookedAt(row.revision) })
    (need?.why ?: view.point.valueOrNull()?.shaken)?.let { Banner(it, Glyphs.Risk, Tone.Working) }

    Wording(row, view.point, actions)
    if (need != null && need.agreed.isNotEmpty()) Agreed(need)
    Positions(view, council, row, need, actions)
    if (need != null) Text(need.waits.sentence(words), Modifier.padding(horizontal = 4.dp), style = NyxType.small, color = Nyx.colors.muted)
    if (!council.closed) Deciding(view, row, need, changed, actions)
    NyxButton(stringResource(R.string.council_go_talk), actions.openTalk, Modifier.fillMaxWidth(), ButtonLook.Text)
}

@Composable
private fun Wording(row: CouncilRow, point: Loaded<CouncilPoint>, actions: DecisionActions) = NyxCard(Modifier.fillMaxWidth(), spacing = 8.dp) {
    val words = rememberWords()
    Text(stringResource(R.string.council_in_force, revisionWord(row.revision, words)), style = NyxType.label, color = Nyx.colors.muted)
    when (point) {
        is Loaded.Ready -> {
            Text(point.value.text.ifBlank { stringResource(R.string.council_no_wording) }, style = NyxType.message)
            point.value.met?.let { Text(stringResource(R.string.council_met, it), style = NyxType.small, color = Nyx.colors.muted) }
            point.value.ruled?.why?.takeIf { it.isNotBlank() }?.let { Text(stringResource(R.string.council_ruled_because, it), style = NyxType.small, color = Nyx.colors.muted) }
            point.value.rivals.forEach { Text(stringResource(R.string.council_rival, it.branch, it.text), style = NyxType.small) }
        }
        is Loaded.Failed -> {
            Text(point.message, style = NyxType.small, color = Nyx.colors.bad)
            NyxButton(stringResource(R.string.try_again), actions.readAgain, look = ButtonLook.Outlined)
        }
        Loaded.Loading -> SkeletonBar(14.dp, Modifier.fillMaxWidth().described(stringResource(R.string.council_reading)))
    }
}

@Composable
private fun Agreed(need: CouncilNeed) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    SectionTitle(stringResource(R.string.council_agreed_so_far))
    ListCard {
        need.agreed.forEachIndexed { at, it ->
            if (at > 0) RowDivider()
            ListRow(it.text, glyph = Glyphs.Done)
        }
    }
}

/** What each holds. While they do not agree it is what they told for this; else it is how they signed. */
@Composable
private fun Positions(view: DecisionView, council: CouncilView, row: CouncilRow, need: CouncilNeed?, actions: DecisionActions) {
    val words = rememberWords()
    val point = view.point.valueOrNull()
    val positions = if (need != null && need.positions.isNotEmpty()) {
        need.positions.map { Position(it.who, it.text, seatColor(it.seat), it.more(), position(view, row, it, point, actions)) }
    } else {
        point?.stances.orEmpty().map { stance ->
            val more = listOfNotNull(stance.concern?.let { stringResource(R.string.council_concern, it) })
            Position(stance.who, listOf(stanceWord(stance.say, words), stance.why).filter { it.isNotBlank() }.joinToString(". "), council.colorOf(stance.who), more) { Cited(stance.because, actions.openEvidence) }
        }
    }
    if (positions.isNotEmpty()) PositionPair(positions)
}

@Composable
private fun CouncilPosition.more(): List<String> = listOfNotNull(
    wouldChangeIf?.let { stringResource(R.string.council_would_change, it) },
    ifWrong?.let { stringResource(R.string.council_if_wrong, it) },
    stringResource(R.string.council_not_fair).takeIf { fair == "not fair" },
)

private fun position(view: DecisionView, row: CouncilRow, position: CouncilPosition, point: CouncilPoint?, actions: DecisionActions): @Composable () -> Unit = {
    position.evidence?.let { Cited(listOf(it), actions.openEvidence) }
    if (point?.text?.trim() == position.text.trim()) {
        Text(stringResource(R.string.council_is_in_force), style = NyxType.smallStrong, color = Nyx.colors.onTint)
    } else {
        NyxButton(
            stringResource(R.string.council_take_words),
            { actions.reword(row, position.text) },
            Modifier.fillMaxWidth(),
            ButtonLook.Neutral,
            enabled = view.around.online && !view.busy && point?.revision == row.revision,
        )
    }
}

@Composable
private fun Deciding(view: DecisionView, row: CouncilRow, need: CouncilNeed?, changed: Boolean, actions: DecisionActions) {
    val can = view.around.online && !view.busy
    val point = view.point.valueOrNull()
    val confirms = need != null && need.kind != NeedKind.DECIDE
    if (row.settled && !confirms) {
        NyxButton(stringResource(R.string.council_reopen), actions.reopen, Modifier.fillMaxWidth(), ButtonLook.Outlined, enabled = can)
        return
    }
    if (row.hash != null) {
        // What is not read whole, or is another by now, is not decided.
        val whole = point?.revision == row.revision && !changed
        val why = when {
            !view.around.online -> R.string.council_mac_away
            changed -> R.string.council_read_first
            !whole -> R.string.council_reading_words
            else -> null
        }?.let { stringResource(it) }
        val words = if (confirms) {
            HoldWords(stringResource(R.string.council_hold_confirm), stringResource(R.string.council_still_holds), stringResource(R.string.council_confirm))
        } else {
            HoldWords(stringResource(R.string.council_hold_rule), stringResource(R.string.council_rule), stringResource(R.string.council_confirm))
        }
        Text(stringResource(R.string.council_you_decide_for, revisionWord(row.revision, rememberWords())), Modifier.padding(horizontal = 4.dp), style = NyxType.small, color = Nyx.colors.muted)
        HoldButton(row.revision, words, { actions.act(if (confirms) CouncilDo.confirm(row) else CouncilDo.rule(row, true, "")) }, enabled = can && whole, why = why)
        NyxButton(stringResource(R.string.council_own_words), { actions.ownWords(point?.text.orEmpty()) }, Modifier.fillMaxWidth(), ButtonLook.Outlined, enabled = can && whole)
        NyxButton(stringResource(R.string.council_reject), actions.reject, Modifier.fillMaxWidth(), ButtonLook.Danger, enabled = can && whole)
    }
    if (confirms) NyxButton(stringResource(R.string.council_reopen), actions.reopen, Modifier.fillMaxWidth(), ButtonLook.Outlined, enabled = can)
    if (need == null || need.offers("better_evidence")) Way(R.string.council_want_evidence, can) { actions.act(CouncilDo.wantEvidence(row.id)) }
    if (need == null || need.offers("another_idea")) Way(R.string.council_third_idea, can) { actions.act(CouncilDo.thirdIdea(row.id)) }
    if (need == null || need.offers("later")) Way(R.string.council_later, can) { actions.act(CouncilDo.later(row.id)) }
}

@Composable
private fun Way(text: Int, enabled: Boolean, onClick: () -> Unit) = NyxButton(stringResource(text), onClick, Modifier.fillMaxWidth(), ButtonLook.Neutral, enabled = enabled)
