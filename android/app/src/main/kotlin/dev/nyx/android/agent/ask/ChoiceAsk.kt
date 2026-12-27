package dev.nyx.android.agent.ask

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.askTitle
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.words.rememberWords

@Composable
internal fun ChoiceAsk(agent: String, ask: AgentAsk.Choice, gate: TapGate, shape: DockShape, actions: AskActions) =
    Panel(
        shape,
        answers = {
            NyxButton(
                stringResource(R.string.agent_reply_else),
                { gate.pass(actions.replyInstead) },
                Modifier.fillMaxWidth(),
                ButtonLook.Text,
                ButtonSize.Small,
                enabled = !gate.answered,
            )
        },
    ) {
        AskHeader(askTitle(agent, ask, rememberWords()))
        AskQuestion(ask.question, shape)
        Options(ask.options, enabled = !gate.answered) { index -> gate.answer { actions.choose(ask.id, index) } }
    }

@Composable
internal fun Options(options: List<AgentAsk.Option>, enabled: Boolean, onChoose: (Int) -> Unit) =
    options.forEachIndexed { index, option ->
        val colors = Nyx.colors
        val shape = RoundedCornerShape(18.dp)
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 72.dp)
                .clip(shape)
                .border(1.dp, if (enabled) colors.muted else colors.line, shape)
                .clickable(enabled = enabled, role = Role.Button) { onChoose(index) }
                .padding(horizontal = 17.dp, vertical = 13.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(32.dp).background(if (enabled) colors.tint else colors.sunken, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "${index + 1}",
                    style = AgentType.optionNumber,
                    color = if (enabled) colors.onTint else colors.muted,
                )
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(option.label, style = AgentType.option, color = if (enabled) colors.ink else colors.muted)
                option.note?.let { Text(it, style = NyxType.rowText, color = colors.muted) }
            }
        }
    }
