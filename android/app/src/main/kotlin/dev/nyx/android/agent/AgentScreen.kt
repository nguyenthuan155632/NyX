package dev.nyx.android.agent

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.R
import dev.nyx.android.agent.debug.AgentDebugMenu
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.Workspace

/** Keeps the conversation open while the phone is turned, and closes it with the screen. */
private class OpenConversation(val session: AgentSession) : ViewModel() {
    override fun onCleared() = session.close()
}

/** The conversation of the agent in [pane]. [terminal] is its terminal, for screens wide enough to show both. */
@Composable
fun AgentScreen(
    agents: AgentLink,
    voice: VoiceSource,
    workspace: Workspace?,
    pane: Long,
    bottom: Dp,
    onBack: () -> Unit,
    onTerminal: () -> Unit,
    onRetry: () -> Unit,
    terminal: (@Composable () -> Unit)? = null,
) {
    val session = viewModel(key = "conversation $pane") { OpenConversation(agents.open(pane)) }.session
    val status by session.status.collectAsStateWithLifecycle()
    val items by session.items.collectAsStateWithLifecycle()
    val ask by session.ask.collectAsStateWithLifecycle()
    val unsent by session.unsent.collectAsStateWithLifecycle()
    val tab = workspace?.windows.orEmpty().flatMap { it.tabs }.find { tab -> tab.panes.any { it.id == pane } }

    AgentDebugMenu(session) { gesture ->
        AgentPage(
            view = AgentView(
                name = tab?.panes?.find { it.id == pane }?.name ?: stringResource(R.string.agent_unnamed),
                place = tab?.title,
                folder = tab?.folder,
                status = status,
                items = items,
                ask = ask,
                unsent = unsent,
            ),
            voice = voice,
            bottom = bottom,
            actions = AgentActions(
                back = onBack,
                openTerminal = onTerminal,
                reply = session::reply,
                approve = session::approve,
                deny = session::deny,
                choose = session::choose,
                detail = session::detail,
                restart = session::restart,
                retry = onRetry,
                takeUnsent = session::takeUnsent,
                older = session::older,
            ),
            titleModifier = gesture,
            terminal = terminal,
        )
    }
}
