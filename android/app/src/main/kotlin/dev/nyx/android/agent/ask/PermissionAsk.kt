package dev.nyx.android.agent.ask

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.askTitle
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentAsk.Permission
import dev.nyx.android.words.rememberWords

/** Asks whether the agent may do something. What can't be undone is asked twice. */
@Composable
internal fun PermissionAsk(agent: String, ask: Permission, gate: TapGate, shape: DockShape, actions: AskActions) {
    var confirming by rememberSaveable(ask.id) { mutableStateOf(false) }
    val approve = { gate.answer { actions.approve(ask.id) } }
    val deny = { gate.answer { actions.deny(ask.id) } }

    BackHandler(enabled = confirming) { confirming = false }
    Panel(
        shape,
        answers = {
            if (confirming) {
                // stringResource(R.string.agent_go_back) is where stringResource(R.string.agent_approve_once) was, so that a double tap approves nothing.
                Answers(
                    shape,
                    first = { AnswerButton(stringResource(R.string.agent_go_back), { confirming = false }, it, ButtonLook.Outlined, shape) },
                    second = {
                        val yes = stringResource(R.string.agent_approve_yes)
                        AnswerButton(yes, approve, it, ButtonLook.Grave, shape, enabled = !gate.answered)
                    },
                )
                NyxButton(stringResource(R.string.home_deny), deny, Modifier.fillMaxWidth(), ButtonLook.Text, ButtonSize.Small, enabled = !gate.answered)
            } else {
                Answers(
                    shape,
                    first = {
                        val onApprove = { if (ask.isGrave) gate.pass { confirming = true } else approve() }
                        val look = if (ask.isGrave) ButtonLook.Outlined else ButtonLook.Primary
                        AnswerButton(stringResource(R.string.agent_approve_once), onApprove, it, look, shape, Glyphs.Yes, !gate.answered)
                    },
                    second = {
                        AnswerButton(stringResource(R.string.home_deny), deny, it, ButtonLook.Outlined, shape, Glyphs.No, !gate.answered)
                    },
                )
                NyxButton(
                    stringResource(R.string.agent_reply_else),
                    { gate.pass(actions.replyInstead) },
                    Modifier.fillMaxWidth(),
                    ButtonLook.Text,
                    ButtonSize.Small,
                    enabled = !gate.answered,
                )
            }
        },
    ) {
        AskHeader(askTitle(agent, ask, rememberWords()))
        AskQuestion(when {
                !confirming -> ask.question
                ask.isCut -> stringResource(R.string.agent_approve_unseen)
                else -> stringResource(R.string.agent_approve_grave)
            }, shape)
        ask.command?.let { Command(if (ask.isCut) it.take(MOST_SHOWN) + "…" else it, shape) }
        Place(ask, shape)
        if (!confirming && ask.isCut) {
            RiskNote(stringResource(R.string.agent_command_cut))
        } else if (!confirming && ask.risky) {
            RiskNote(stringResource(R.string.agent_no_undo))
        }
    }
}

/** The two answers: below each other, or side by side where there is little height, the approving one last. */
@Composable
private fun ColumnScope.Answers(
    shape: DockShape,
    first: @Composable (Modifier) -> Unit,
    second: @Composable (Modifier) -> Unit,
) {
    if (shape is DockShape.Beside) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            second(Modifier.weight(1f))
            first(Modifier.weight(1.3f))
        }
    } else {
        first(Modifier.fillMaxWidth())
        second(Modifier.fillMaxWidth())
    }
}

@Composable
private fun AnswerButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier,
    look: ButtonLook,
    shape: DockShape,
    glyph: Glyph? = null,
    enabled: Boolean = true,
) {
    val size = if (shape is DockShape.Beside) ButtonSize.Main else ButtonSize.Answer
    NyxButton(text, onClick, modifier, look, size, enabled, glyph)
}

/** Of a command that did not come whole. */
private const val MOST_SHOWN = 2_000

/** The whole command, unless the Mac cut it, which is said: it is what is being approved. */
@Composable
private fun Command(text: String, shape: DockShape) = Text(
    text,
    Modifier
        .fillMaxWidth()
        .background(TerminalColors.Dark.background, RoundedCornerShape(14.dp))
        .padding(horizontal = 16.dp, vertical = if (shape is DockShape.Beside) 12.dp else 14.dp),
    style = AgentType.command,
    color = TerminalColors.Dark.foreground,
)

@Composable
private fun Place(ask: Permission, shape: DockShape) {
    // Lying on its side, the phone has room for the folder only. For a risky command the branch matters.
    val branch = ask.branch?.takeIf { shape is DockShape.Below || ask.risky }
    if (ask.folder == null && branch == null) return
    // Never cut: where a command runs belongs to what is approved.
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        ask.folder?.let { PlaceName(Glyphs.Folder, 16.dp, stringResource(R.string.agent_folder), it) }
        branch?.let { PlaceName(Glyphs.Branch, 15.dp, stringResource(R.string.home_branch), it) }
    }
}

@Composable
private fun PlaceName(glyph: Glyph, size: Dp, kind: String, name: String) = Row(
    horizontalArrangement = Arrangement.spacedBy(6.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    GlyphIcon(glyph, size, Nyx.colors.muted, description = kind)
    Text(name, style = NyxType.path, color = Nyx.colors.muted)
}

@Composable
private fun RiskNote(text: String) = Row(
    Modifier
        .fillMaxWidth()
        .background(Nyx.colors.badSoft, RoundedCornerShape(16.dp))
        .padding(horizontal = 14.dp, vertical = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    GlyphIcon(Glyphs.Risk, 21.dp, Nyx.colors.bad)
    Text(text, style = AgentType.riskNote)
}
