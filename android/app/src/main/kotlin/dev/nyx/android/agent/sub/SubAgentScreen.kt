package dev.nyx.android.agent.sub

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.main.currentTime

/** Keeps it open while the screen exists, and the one that started it, whose step says how it does. */
private class OpenSub(agents: AgentLink, pane: Long, parent: String?, item: String) : ViewModel() {
    val parent = if (parent == null) agents.open(pane) else agents.openSub(pane, parent)
    val session = agents.openSub(pane, item)
    val pictures = PictureStore { of, picture, side -> agents.picture(pane, of, picture, side, item) }

    override fun onCleared() {
        session.close()
        parent.close()
    }
}

/**
 * The conversation of the subagent that the step [item] in [pane] started. [parent] is the step that started the
 * subagent it belongs to, when it is one of those.
 */
@Composable
fun SubAgentScreen(
    agents: AgentLink,
    pane: Long,
    parent: String?,
    item: String,
    name: String,
    closed: Boolean,
    bottom: Dp,
    onBack: () -> Unit,
    onRetry: () -> Unit,
    onOpen: (AgentItem.Step) -> Unit,
    onAnswer: () -> Unit,
) {
    val open = viewModel(key = "subagent $pane $item") { OpenSub(agents, pane, parent, item) }
    val session = open.session
    val status by session.status.collectAsStateWithLifecycle()
    val items by session.items.collectAsStateWithLifecycle()
    val ask by session.ask.collectAsStateWithLifecycle()
    val info by session.info.collectAsStateWithLifecycle()
    val refusal by session.refusal.collectAsStateWithLifecycle()
    val readingOlder by session.readingOlder.collectAsStateWithLifecycle()
    val around by open.parent.items.collectAsStateWithLifecycle()
    val step = remember(around, item) { around.find { it.id == item } as? AgentItem.Step }
    val actions = remember(open, onBack, onRetry, onOpen, onAnswer) {
        SubAgentActions(onBack, onRetry, session::detail, session::older, { open.parent.detail(item) }, onOpen, onAnswer)
    }
    SubAgentPage(
        SubAgentView(step?.agent?.name ?: name, step, status, items, ask, info, refusal, currentTime(items), readingOlder, closed && status !is AgentStatus.ReadOnly, stepGone = step == null && around.isNotEmpty()),
        open.pictures,
        bottom,
        actions,
    )
}
