package dev.nyx.android.council

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuestionCard
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilNeed
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.NeedKind
import dev.nyx.android.words.rememberWords
import kotlinx.serialization.json.JsonElement

/** Where the cards of a Council lead. */
class CouncilActions(
    val act: (JsonElement) -> Unit,
    /** To one point, or to the talk about none when it is empty. */
    val openPoint: (String) -> Unit,
    val openDecision: (String) -> Unit,
    val openPlan: () -> Unit,
    val openBranch: (String?) -> Unit,
    /** To write, to the seat with this id or to both. */
    val write: (seat: String?) -> Unit,
    val openMore: () -> Unit,
    val openLanding: () -> Unit,
    val openLost: (seat: String) -> Unit,
    val taps: TapActions,
)

/** Needs that have a page or a button here. The rest is done on the Mac. */
private fun CouncilView.leads(need: CouncilNeed, actions: CouncilActions): Pair<Int, () -> Unit>? {
    val on = need.on.orEmpty()
    return when (need.kind) {
        NeedKind.DECIDE -> R.string.council_go_decide to { actions.openDecision(on) }
        NeedKind.CONFIRM, NeedKind.SHAKEN -> R.string.council_go_look to { actions.openDecision(on) }
        NeedKind.APPROVE -> R.string.council_go_plan to actions.openPlan
        NeedKind.REOPEN, NeedKind.RIVAL, NeedKind.SUGGESTION -> R.string.council_go_look to { actions.openPoint(on) }
        NeedKind.QUESTION -> R.string.council_go_answer to { actions.write(seats.find { it.name == need.who }?.id) }
        NeedKind.LOST -> R.string.council_go_lost to { actions.openLost(on) }
        NeedKind.REVEAL -> R.string.council_go_reveal to { actions.act(CouncilDo.reveal(on)) }
        NeedKind.TALK_RESTS -> R.string.council_write_both to { actions.write(null) }
        NeedKind.LAND -> (R.string.council_go_land to actions.openLanding).takeIf { mayLand && joined != null }
        "challenge" -> R.string.council_go_challenge to { actions.act(CouncilDo.challenge) }
        else -> null
    }
}

/** What waits for the person first, on the one filled card. */
@Composable
internal fun NeedCard(view: CouncilView, need: CouncilNeed, of: Int, enabled: Boolean, actions: CouncilActions, modifier: Modifier = Modifier) {
    val words = rememberWords()
    QuestionCard(stringResource(R.string.council_needs_you), if (of > 1) stringResource(R.string.council_first_of, of) else "", view.line(need, words), modifier) {
        // A question of an agent has its words beside it.
        if (need.kind == NeedKind.QUESTION && need.text != null) Text(need.text, style = NyxType.message)
        if (need.kind == NeedKind.DECIDE || !need.waits.isNothing) Text(need.waits.sentence(words), style = NyxType.small)
        Buttons(view, need, enabled, actions)
    }
}

@Composable
private fun ColumnScope.Buttons(view: CouncilView, need: CouncilNeed, enabled: Boolean, actions: CouncilActions) {
    if (need.kind == NeedKind.VOUCH) {
        val id = need.has("id") ?: return
        NyxButton(stringResource(R.string.council_vouch_yes), { actions.act(CouncilDo.vouch(id, true)) }, Modifier.fillMaxWidth(), ButtonLook.OnAccent, enabled = enabled)
        NyxButton(stringResource(R.string.council_vouch_no), { actions.act(CouncilDo.vouch(id, false)) }, Modifier.fillMaxWidth(), ButtonLook.OnAccentOutlined, enabled = enabled)
        return
    }
    val leads = view.leads(need, actions) ?: return Text(stringResource(R.string.council_on_mac), style = NyxType.small)
    // What only opens a page can be done without a link too.
    val sends = need.kind == NeedKind.REVEAL || need.kind == "challenge"
    NyxButton(stringResource(leads.first), leads.second, Modifier.fillMaxWidth(), ButtonLook.OnAccent, enabled = enabled || !sends)
}

/** What else there is, each in a line. */
@Composable
internal fun OtherNeeds(view: CouncilView, needs: List<CouncilNeed>, enabled: Boolean, actions: CouncilActions, modifier: Modifier = Modifier) = ListCard(modifier) {
    val words = rememberWords()
    needs.forEachIndexed { at, need ->
        if (at > 0) RowDivider()
        // One that can be answered with yes or no is answered when it is the first.
        val leads = view.leads(need, actions)?.takeIf { enabled || (need.kind != NeedKind.REVEAL && need.kind != "challenge") }
        ListRow(view.line(need, words), note = leads?.let { stringResource(it.first) } ?: stringResource(if (need.kind == NeedKind.VOUCH) R.string.council_comes_next else R.string.council_on_mac), onClick = leads?.second)
    }
}
