package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.words.rememberWords

/** All that is known of what the agent runs with. */
@Composable
fun InfoSheet(agent: String, info: AgentInfo, onDismiss: () -> Unit) = NyxSheet(onDismiss, stringResource(R.string.agent_info_title, agent)) {
    val rows = listOf(
        R.string.agent_info_model to info.model,
        R.string.agent_info_effort to info.effort,
        R.string.agent_info_context to info.context(rememberWords()),
        R.string.agent_info_cost to info.cost,
        R.string.agent_info_mode to info.mode,
        R.string.agent_folder to info.cwd,
        R.string.home_branch to info.branch,
    ).filter { !it.second.isNullOrBlank() }
    ListCard {
        rows.forEachIndexed { index, (label, value) ->
            if (index > 0) RowDivider()
            val path = label == R.string.agent_folder || label == R.string.home_branch
            Fact(stringResource(label), value.orEmpty(), if (path) NyxType.path else NyxType.listTitle) {
                if (label == R.string.agent_info_context) info.contextPct?.let { Meter(it / 100f) }
            }
        }
    }
}

@Composable
private fun Fact(label: String, value: String, style: TextStyle, below: @Composable () -> Unit) = Column(
    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp).semantics(mergeDescendants = true) {},
    Arrangement.spacedBy(8.dp),
) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.width(96.dp), style = NyxType.listNote, color = Nyx.colors.muted)
        SelectionContainer(Modifier.weight(1f)) { Text(value, style = style) }
    }
    below()
}

/** How much of something is used, from 0 to 1. The number stands over it. */
@Composable
private fun Meter(share: Float) = Box(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(Nyx.colors.sunken)) {
    Box(Modifier.fillMaxWidth(share.coerceIn(0f, 1f)).fillMaxHeight().background(Nyx.colors.accent, CircleShape))
}
