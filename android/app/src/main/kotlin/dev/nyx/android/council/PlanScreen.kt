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
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.HoldButton
import dev.nyx.android.design.HoldWords
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.design.Tone
import dev.nyx.android.link.ChangedPart
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilNeed
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NeedKind
import dev.nyx.android.settings.SettingsColumn
import dev.nyx.android.words.rememberWords
import kotlinx.serialization.json.JsonElement

class PlanView(
    val around: Around,
    val council: Loaded<CouncilView>,
    /** The whole hash of the plan that the person had before their eyes. */
    val looked: String?,
    val taps: List<CouncilTap>,
    val busy: Boolean,
    val said: String?,
)

class PlanActions(
    val act: (JsonElement) -> Unit,
    val lookedAt: (String) -> Unit,
    val openDecision: (String) -> Unit,
    val back: () -> Unit,
    val taps: TapActions,
    val hush: () -> Unit,
)

/** What is approved with a plan, with all that changed since the last time, and the button for this plan and no other. */
@Composable
fun PlanScreen(view: PlanView, actions: PlanActions) = CouncilFrame(stringResource(R.string.council_plan), view.around, view.council, view.said, actions.hush) { council ->
    val need = council.needs.find { it.kind == NeedKind.APPROVE }
    if (need == null && view.taps.isEmpty()) {
        val (title, text) = if (council.plan.holds) R.string.council_plan_is_good to R.string.council_plan_is_good_text else R.string.council_plan_not_ready to R.string.council_plan_not_ready_text
        EmptyState(if (council.plan.holds) Glyphs.Done else Glyphs.Agents, stringResource(title), stringResource(text, council.plan.name), tone = if (council.plan.holds) Tone.Finished else Tone.Quiet, bottom = view.around.bottom) {
            NyxButton(stringResource(R.string.back), actions.back, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
        return@CouncilFrame
    }
    SettingsColumn(view.around.bottom, 16.dp) {
        view.taps.forEach { TapCard(it, council, view.around.online, view.busy, actions.taps) }
        if (need != null) Plan(view, council, need, actions)
    }
}

@Composable
private fun Plan(view: PlanView, council: CouncilView, need: CouncilNeed, actions: PlanActions) {
    val words = rememberWords()
    Column(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(4.dp)) {
        Text(stringResource(R.string.council_ready_for_approval), Modifier.semantics { heading() }, style = NyxType.question)
        Text(council.plan.name, style = NyxType.statusStrong, color = Nyx.colors.muted)
        Text(council.sentence(words), style = NyxType.status)
    }
    val changed = view.looked != null && view.looked != council.plan.hash
    if (changed) Banner(stringResource(R.string.council_plan_changed), Glyphs.Info, Tone.Working, action = stringResource(R.string.council_have_read), onAction = { actions.lookedAt(council.plan.hash) })
    if (need.changed.isNotEmpty()) {
        SectionTitle(stringResource(if (need.changed.any { it.was != null }) R.string.council_changed else R.string.council_contains))
        need.changed.forEach { Changed(council, it, actions) }
    }
    if (need.objections.isNotEmpty()) {
        SectionTitle(stringResource(R.string.council_objections))
        NyxCard(Modifier.fillMaxWidth()) {
            need.objections.forEach {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(stringResource(R.string.council_objects_to, it.who, council.row(it.decision)?.title ?: it.decision), style = NyxType.label, color = council.colorOf(it.who))
                    if (it.why.isNotBlank()) Text(it.why, style = NyxType.listNote)
                }
            }
        }
    }
    if (need.commands.isNotEmpty()) {
        SectionTitle(stringResource(R.string.council_commands))
        NyxCard(Modifier.fillMaxWidth(), spacing = 8.dp) { need.commands.forEach { Text(it, style = NyxType.path) } }
    }
    // Nobody approves what does not stand here.
    val isCut = need.cut.isNotEmpty() || need.changed.size >= MOST_CHANGED
    if (isCut) Banner(stringResource(R.string.council_plan_cut), Glyphs.Info, Tone.Working)
    val why = when {
        !view.around.online -> R.string.council_mac_away
        isCut -> R.string.council_approve_on_mac
        changed -> R.string.council_read_first
        else -> null
    }
    Text(stringResource(R.string.council_you_approve, council.plan.name), Modifier.padding(horizontal = 4.dp), style = NyxType.small, color = Nyx.colors.muted)
    HoldButton(
        council.plan.hash,
        HoldWords(stringResource(R.string.council_hold_approve), stringResource(R.string.council_approve), stringResource(R.string.council_confirm)),
        { actions.act(CouncilDo.approve(council.plan.hash)) },
        enabled = view.around.online && !view.busy && !changed && !isCut && need.has("plan") == council.plan.hash,
        why = why?.let { stringResource(it) },
    )
}

/** What a part was, over what it is now. */
@Composable
private fun Changed(council: CouncilView, part: ChangedPart, actions: PlanActions) {
    val row = council.row(part.part)
    val gone = stringResource(R.string.council_was, part.was.orEmpty())
    NyxCard(Modifier.fillMaxWidth(), if (row != null) ({ actions.openDecision(row.id) }) else null, spacing = 6.dp) {
        Text(row?.title ?: part.title ?: part.part, style = NyxType.cardTitle)
        if (part.was != null) Text(gone, style = NyxType.listNote, color = Nyx.colors.muted, textDecoration = TextDecoration.LineThrough)
        if (part.now != null) Text(part.now, style = NyxType.note)
    }
}

/** The Mac sends no more than this, and does not say how many there are. */
private const val MOST_CHANGED = 40
