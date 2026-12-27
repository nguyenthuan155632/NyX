package dev.nyx.android.agent.steps

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.design.ChangeCount
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.StepDetail

/** What a step changed or printed. Until it has come, the few lines that matter most, if the step has some. */
@Composable
fun StepSheet(step: Step, online: Boolean, onDetail: () -> Unit, onDismiss: () -> Unit) {
    val colors = Nyx.colors
    val detail = step.detail
    if (detail.isMissing && online) LaunchedEffect(step.id) { onDetail() }
    NyxSheet(onDismiss) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphIcon(step.kind.glyph(), 20.dp, if (step.failed) colors.bad else colors.muted)
            Text(step.title, Modifier.weight(1f).semantics { heading() }, style = AgentType.sectionTitle)
            ChangeCount(step.added, step.removed)
        }
        (step.result ?: step.note)?.let {
            Text(it, style = NyxType.path, color = if (step.failed) colors.bad else colors.muted)
        }
        when {
            detail is StepDetail.Diff -> DiffBlock(detail.lines, step.title)
            detail is StepDetail.Output -> CodeBlock(detail.text)
            else -> {
                step.excerpt?.let { CodeBlock(it) }
                Text(
                    detail.missing(online, R.string.agent_step_reading),
                    style = NyxType.small,
                    color = colors.muted,
                )
            }
        }
    }
}

/** Whether it is still to be read. */
internal val StepDetail?.isMissing: Boolean get() = this == null || this is StepDetail.Unread

/** What stands in the place of a detail that is not there: that it is being [read], or why it is not. */
@Composable
internal fun StepDetail?.missing(online: Boolean, @StringRes read: Int): String = when {
    !online -> stringResource(R.string.agent_step_offline)
    this is StepDetail.Unread -> why
    else -> stringResource(read)
}
