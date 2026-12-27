package dev.nyx.android.terminal

import android.content.ClipData
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.Workspace
import dev.nyx.android.main.currentTime
import dev.nyx.android.voice.VoiceSheet
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** How long the view has to keep its size before the pane on the Mac takes it. The keyboard slides in meanwhile. */
private const val SETTLED_MS = 150L

/** What a new pane or tab may take to show up before the screen stays where it is. */
private const val NEW_PANE_MS = 5_000L

/** One pane of the Mac, to read and to type into. It starts at [pane] and can go on to others from there. */
@Composable
fun TerminalScreen(
    window: Long,
    tab: Long,
    pane: Long,
    link: NyxLink,
    terminals: TerminalLink,
    store: TerminalStore,
    onBack: () -> Unit,
) {
    var tabId by rememberSaveable { mutableLongStateOf(tab) }
    var paneId by rememberSaveable { mutableLongStateOf(pane) }
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val place = remember(workspace, window, tabId, paneId) { workspace.place(window, tabId, paneId) }
    val scope = rememberCoroutineScope()

    val keyboard = WindowInsets.ime
    val density = LocalDensity.current
    var keepTyping by remember { mutableStateOf(false) }
    fun goTo(pane: Long) {
        keepTyping = keyboard.getBottom(density) > 0
        paneId = pane
    }

    /** A text on its way to the agent of another pane, which has to open first. */
    var forAgent by remember { mutableStateOf<String?>(null) }

    /** Waits for a pane that is not there yet, and goes to it. */
    fun follow(change: () -> Unit) {
        val known = link.workspace.value.allPanes(window).map { it.second }.toSet()
        change()
        scope.launch {
            val added = withTimeoutOrNull(NEW_PANE_MS) {
                link.workspace.first { now -> now.allPanes(window).any { it.second !in known } }
                    .allPanes(window).first { it.second !in known }
            } ?: return@launch
            tabId = added.first
            goTo(added.second)
        }
    }

    key(paneId) {
        val session = remember { terminals.open(paneId) }
        DisposableEffect(session) { onDispose { session.close() } }
        LaunchedEffect(forAgent) {
            val text = forAgent ?: return@LaunchedEffect
            session.status.first { it == TermStatus.Live }
            session.paste(text)
            forAgent = null
        }
        PaneTerminal(
            place = place,
            session = session,
            link = link,
            store = store,
            onBack = onBack,
            startTyping = keepTyping,
            onPane = ::goTo,
            onNewTab = { follow { link.newTab(window) } },
            onSplit = { right -> follow { session.split(right) } },
            onSendToAgent = { agent, text ->
                goTo(agent)
                forAgent = text
            },
        )
    }
}

@Composable
private fun PaneTerminal(
    place: TerminalPlace,
    session: TerminalSession,
    link: NyxLink,
    store: TerminalStore,
    startTyping: Boolean,
    onBack: () -> Unit,
    onPane: (Long) -> Unit,
    onNewTab: () -> Unit,
    onSplit: (right: Boolean) -> Unit,
    onSendToAgent: (agent: Long, text: String) -> Unit,
) {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val settings by store.settings.collectAsStateWithLifecycle()
    val status by session.status.collectAsStateWithLifecycle()
    val terminal = remember { TerminalState(session, session.screen.value) }
    val keys = remember {
        TerminalKeys(
            session,
            onPaste = {
                scope.launch {
                    val text = clipboard.getClipEntry()?.clipData?.text(context)
                    if (!text.isNullOrEmpty()) session.paste(text)
                    terminal.toBottom()
                }
            },
            onTyped = {
                terminal.selection = null
                terminal.toBottom()
            },
        )
    }
    var pinching by remember { mutableStateOf<Float?>(null) }
    var sheet by remember { mutableStateOf<Sheet?>(null) }
    val currentPlace by rememberUpdatedState(place)

    LaunchedEffect(Unit) { session.screen.collect { if (it != null) terminal.show(it) } }
    ReportSize(terminal, session, live = status == TermStatus.Live, pinching = pinching != null)
    BackHandler(terminal.selection != null) { terminal.selection = null }

    fun closePane(force: Boolean) {
        scope.launch {
            val next = currentPlace.nextBest
            when (val answer = session.closePane(force)) {
                CloseAnswer.Closed -> if (next != null) onPane(next) else onBack()
                is CloseAnswer.Running -> sheet = Sheet.Close(answer.command)
                CloseAnswer.Unreachable -> Unit
            }
        }
    }

    fun withSelection(use: suspend (String) -> Unit) {
        scope.launch {
            val text = terminal.selectedText()
            terminal.selection = null
            if (text.isNotEmpty()) use(text)
        }
    }

    TerminalFrame(
        FrameState(place, status, terminal, settings, keys.held, pinching, keys, startTyping),
        FrameActions(
            back = onBack,
            more = { sheet = Sheet.Panes },
            pane = onPane,
            retry = link::retry,
            newTab = onNewTab,
            closePane = { closePane(force = false) },
            startAgain = session::restart,
            key = { keys.extra(it.action, onSpeak = { sheet = Sheet.Voice }) },
            surface = SurfaceActions(
                pinch = { pinching = it },
                pinched = {
                    val size = pinching
                    if (size != null) store.change { it.copy(textSize = size) }
                    scope.launch {
                        delay(700)
                        if (pinching == size) pinching = null
                    }
                },
                swipe = { step -> currentPlace.neighbour(step)?.let(onPane) },
            ),
            selection = SelectionActions(
                copy = { withSelection { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Terminal", it))) } },
                sendToAgent = place.agent?.takeIf { status == TermStatus.Live }?.let { agent ->
                    { withSelection { onSendToAgent(agent.id, it) } }
                },
                selectAll = terminal::selectAll,
            ),
        ),
    )

    when (val open = sheet) {
        null -> Unit
        Sheet.Panes -> PanesSheet(
            place = place,
            now = currentTime(place),
            enabled = status !is TermStatus.ReadOnly,
            actions = PaneActions(onPane, onSplit, onNewTab, { closePane(force = false) }),
            onDismiss = { sheet = null },
        )
        is Sheet.Close -> ClosePaneSheet(
            name = place.current?.name ?: "this pane",
            command = open.command,
            onClose = { closePane(force = true) },
            onDismiss = { sheet = null },
        )
        Sheet.Voice -> VoiceSheet(onResult = { keys.type(it) }, onDismiss = { sheet = null })
    }
}

private sealed interface Sheet {
    data object Panes : Sheet
    data class Close(val command: String) : Sheet
    data object Voice : Sheet
}

/** Tells the Mac how many cells there is room for, once the view and the text size have settled. */
@Composable
private fun ReportSize(terminal: TerminalState, session: TerminalSession, live: Boolean, pinching: Boolean) {
    val size = terminal.size
    val fit = terminal.grid?.takeIf { size.width > 0 && size.height > 0 }?.fit(size.width, size.height) ?: return
    LaunchedEffect(fit, live, pinching) {
        if (!live || pinching) return@LaunchedEffect
        delay(SETTLED_MS)
        session.resize(fit.cols, fit.rows)
    }
}

/** All the text on the clipboard, also what is there as a link or with a style. */
private fun ClipData.text(context: Context): String =
    (0 until itemCount).joinToString("\n") { getItemAt(it).coerceToText(context) }

/** The panes of a window as pairs of tab and pane. */
private fun Workspace?.allPanes(window: Long): List<Pair<Long, Long>> =
    this?.windows.orEmpty().filter { it.id == window }.flatMap { it.tabs }.flatMap { tab -> tab.panes.map { tab.id to it.id } }
