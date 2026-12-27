package dev.nyx.android.agent.sub

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentSide
import dev.nyx.android.agent.AgentTopBar
import dev.nyx.android.agent.ConversationEnd
import dev.nyx.android.agent.ConversationList
import dev.nyx.android.agent.InfoSheet
import dev.nyx.android.agent.OfflineBanner
import dev.nyx.android.agent.OpenedOverPage
import dev.nyx.android.agent.ReadingSkeleton
import dev.nyx.android.agent.markdown.MarkdownText
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.rememberOpened
import dev.nyx.android.agent.steps.isMissing
import dev.nyx.android.agent.steps.missing
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tone
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.StepDetail
import dev.nyx.android.link.SubAgent
import dev.nyx.android.words.rememberWords

/** A subagent as its page shows it. */
data class SubAgentView(
    /** Known before anything is read. */
    val name: String,
    /** The step that started it, in the conversation of the one that did. */
    val step: AgentItem.Step?,
    val status: AgentStatus,
    val items: List<AgentItem>,
    val ask: AgentAsk? = null,
    val info: AgentInfo? = null,
    val refusal: String? = null,
    val now: Long = System.currentTimeMillis() / 1000,
    val readingOlder: Boolean = false,
    /** The pane of the agent that started it is no longer there. */
    val closed: Boolean = false,
    /** That conversation is there, and the step is not in it any more. */
    val stepGone: Boolean = false,
)

class SubAgentActions(
    val back: () -> Unit,
    val retry: () -> Unit,
    val detail: (id: String) -> Unit,
    val older: () -> Unit,
    /** Reads what it found. */
    val report: () -> Unit,
    /** One that it started itself. */
    val open: (AgentItem.Step) -> Unit,
    /** To the agent, where a question of this one is answered. */
    val answer: () -> Unit,
)

/** The conversation of a subagent. It is only read: what is said here comes from the agent that started it. */
@Composable
fun SubAgentPage(view: SubAgentView, pictures: Pictures, bottom: Dp, actions: SubAgentActions, modifier: Modifier = Modifier) {
    val online = view.status !is AgentStatus.ReadOnly
    val agent = view.step?.agent
    var showsInfo by rememberSaveable { mutableStateOf(false) }
    var showsReport by rememberSaveable { mutableStateOf(false) }
    val opened = rememberOpened(actions.open)
    val onReport = if (agent?.report == true) ({ showsReport = true }) else null
    val time by seconds(view.now, runs = online && !view.closed && agent?.state == SubAgent.State.Running)

    Column(modifier.fillMaxSize()) {
        AgentTopBar(
            name = view.name,
            status = subStatusLine(agent, view.status, time, rememberWords(), view.closed),
            side = AgentSide.Chat,
            onBack = actions.back,
            onSwitch = null,
            info = view.info,
            onInfo = { showsInfo = true },
        )
        if (!online) OfflineBanner(actions.retry)
        val rest = Modifier.weight(1f).fillMaxWidth()
        val last = (view.status as? AgentStatus.ReadOnly)?.let { it.last ?: AgentStatus.Loading } ?: view.status
        when {
            view.items.isNotEmpty() -> ConversationList(
                agent = view.name,
                items = view.items,
                working = (view.status as? AgentStatus.Working).takeUnless { view.closed },
                online = online,
                pictures = pictures,
                bottom = { bottom },
                end = ConversationEnd(
                    question = view.ask?.question?.takeUnless { view.closed },
                    onQuestion = actions.answer,
                    closed = view.closed,
                    onReport = onReport,
                ),
                taps = opened.taps,
                onOlder = actions.older,
                readingOlder = view.readingOlder,
                modifier = rest.alpha(if (online) 1f else 0.6f),
                now = view.now,
                asking = view.ask?.agent?.item,
            )
            last == AgentStatus.Loading -> ReadingSkeleton(rest)
            else -> EmptyState(
                Glyphs.Chat,
                stringResource(R.string.agent_sub_nothing),
                view.refusal ?: stringResource(R.string.agent_nothing),
                rest,
                Tone.Quiet,
                bottom,
            ) { onReport?.let { ReportButton(it) } }
        }
    }

    if (showsInfo && view.info != null) InfoSheet(view.name, view.info) { showsInfo = false }
    if (showsReport) ReportSheet(view.step?.detail, view.stepGone, online, actions.report) { showsReport = false }
    OpenedOverPage(opened, view.items, pictures, online, actions.detail)
}

@Composable
private fun ReportSheet(detail: StepDetail?, gone: Boolean, online: Boolean, onRead: () -> Unit, onDismiss: () -> Unit) {
    if (detail.isMissing && online && !gone) LaunchedEffect(Unit) { onRead() }
    NyxSheet(onDismiss, stringResource(R.string.agent_report)) {
        if (detail is StepDetail.Output) {
            MarkdownText(detail.text, Modifier.padding(bottom = 8.dp))
        } else {
            Text(
                if (gone) stringResource(R.string.agent_report_gone) else detail.missing(online, R.string.agent_report_reading),
                style = NyxType.small,
                color = Nyx.colors.muted,
            )
        }
    }
}
