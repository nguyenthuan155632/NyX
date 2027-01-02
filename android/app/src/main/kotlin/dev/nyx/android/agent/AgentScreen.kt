package dev.nyx.android.agent

import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.R
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.agent.debug.AgentDebugMenu
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.attach.Attaching
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import dev.nyx.android.main.currentTime
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow

/** The link tells on its own thread, where the person may be writing into the same field at that moment. */
private fun Sent.onMain() = Sent({ onMain(done) }) { onMain { failed(it) } }

private val main = Handler(Looper.getMainLooper())

private fun onMain(what: () -> Unit) {
    if (Looper.myLooper() == main.looper) what() else main.post(what)
}

/** Keeps the conversation open while the phone is turned, and closes it with the screen. */
private class OpenConversation(agents: AgentLink, pane: Long) : ViewModel() {
    val session: AgentSession = agents.open(pane)
    private var program: String? = null
    private var commands = newBook()

    private fun newBook() = CommandBook { session.commands() }

    /** Another [program] in the pane has other commands. Null while no agent is known to be there: the last one may go on. */
    fun commandsOf(program: String?): CommandBook {
        if (program != null && program != this.program) {
            if (this.program != null) commands = newBook()
            this.program = program
        }
        return commands
    }

    /** For each menu that the agent has opened: whether the page leaves for it. */
    private val _menus = Channel<Boolean>(Channel.CONFLATED)
    val menus = _menus.receiveAsFlow()

    fun reply(text: String, sent: Sent?) = sent?.onMain().let { session.reply(text, it?.failed, it?.done ?: {}) }

    fun replyForMenu(text: String, leaves: Boolean, sent: Sent?) = sent?.onMain().let {
        session.reply(text, it?.failed) {
            it?.done?.invoke()
            _menus.trySend(leaves)
        }
    }

    val pictures = PictureStore { item, picture, side -> agents.picture(pane, item, picture, side) }

    override fun onCleared() = session.close()
}

/** The conversation of the agent in [pane]. [terminal] is its terminal, for screens wide enough to show both. */
@Composable
fun AgentScreen(
    agents: AgentLink,
    workspace: Workspace?,
    pane: Long,
    bottom: Dp,
    onBack: () -> Unit,
    onTerminal: () -> Unit,
    onRetry: () -> Unit,
    terminal: (@Composable () -> Unit)? = null,
    insteadOfTerminal: (@Composable () -> Unit)? = null,
    onLook: (() -> Unit)? = null,
    onLookBeside: (() -> Unit)? = onLook,
    attaching: Attaching? = null,
    newSession: NewSession? = null,
    onSub: (AgentItem.Step) -> Unit = {},
    /** The agent opened a menu in its terminal. The page leaves for it unless it shows both. */
    onMenu: (leaves: Boolean) -> Unit = {},
) {
    val open = viewModel(key = "conversation $pane") { OpenConversation(agents, pane) }
    val session = open.session
    val status by session.status.collectAsStateWithLifecycle()
    val items by session.items.collectAsStateWithLifecycle()
    val ask by session.ask.collectAsStateWithLifecycle()
    val unsent by session.unsent.collectAsStateWithLifecycle()
    val readingOlder by session.readingOlder.collectAsStateWithLifecycle()
    val info by session.info.collectAsStateWithLifecycle()
    val agentsRunning by session.agentsRunning.collectAsStateWithLifecycle()
    val now = currentTime(workspace)
    val tab = workspace?.windows.orEmpty().flatMap { it.tabs }.find { tab -> tab.panes.any { it.id == pane } }
    val shown = tab?.panes?.find { it.id == pane }
    val program = shown?.takeIf { it.kind == Pane.Kind.Agent }?.name
    val commands = remember(open, program) { open.commandsOf(program) }
    val unnamed = stringResource(R.string.agent_unnamed)
    // Its name stays when the pane is closed while the conversation is open.
    var name by rememberSaveable(pane) { mutableStateOf<String?>(null) }
    LaunchedEffect(shown?.name) { shown?.let { name = it.name } }

    val menu by rememberUpdatedState(onMenu)
    LaunchedEffect(open) { open.menus.collect { menu(it) } }

    val actions = remember(session, onBack, onTerminal, onRetry, onLook, onLookBeside, onSub) {
        AgentActions(
            back = onBack,
            openTerminal = onTerminal,
            reply = open::reply,
            replyForMenu = open::replyForMenu,
            approve = session::approve,
            deny = session::deny,
            choose = session::choose,
            detail = session::detail,
            restart = session::restart,
            retry = onRetry,
            takeUnsent = session::takeUnsent,
            older = session::older,
            openSub = onSub,
            look = onLook,
            lookBeside = onLookBeside,
        )
    }

    AgentDebugMenu(session) { onHoldTitle ->
        AgentPage(
            view = AgentView(
                name = shown?.name ?: name ?: unnamed,
                place = tab?.title,
                folder = tab?.folder,
                status = status,
                items = items,
                ask = ask,
                unsent = unsent,
                since = shown?.takeIf { it.state == Pane.State.Working }?.since,
                now = now,
                readingOlder = readingOlder,
                info = info,
                agentsRunning = agentsRunning,
                // Both have to say so: one of them may be a moment behind.
                dialog = shown?.hasDialog == true && ask == null && status == AgentStatus.Waiting,
                // Without the Mac nobody knows, and the page says already that it is away.
                closed = workspace != null && shown == null && status !is AgentStatus.ReadOnly,
            ),
            bottom = bottom,
            actions = actions,
            onHoldTitle = onHoldTitle,
            terminal = terminal,
            insteadOfTerminal = insteadOfTerminal,
            pictures = open.pictures,
            attaching = attaching,
            newSession = newSession,
            commands = commands,
        )
    }
}
