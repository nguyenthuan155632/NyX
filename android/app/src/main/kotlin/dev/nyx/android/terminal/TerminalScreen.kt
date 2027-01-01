package dev.nyx.android.terminal

import android.content.ClipData
import android.content.Context
import android.content.res.Configuration
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.attach.Outbox
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.Feature
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.isStill
import dev.nyx.android.main.currentTime
import dev.nyx.android.settings.PaneSize
import dev.nyx.android.settings.PaneText
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.terminal.pictures.OpenedShots
import dev.nyx.android.terminal.pictures.PaneShots
import dev.nyx.android.terminal.pictures.ShotMemory
import dev.nyx.android.terminal.pictures.ShotViewer
import dev.nyx.android.voice.VoiceSheet
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** How long the view has to keep its size before the pane on the Mac takes it. The keyboard slides in meanwhile. */
private const val SETTLED_MS = 150L

/** What a new pane or tab may take to show up before the screen stays where it is. */
private const val NEW_PANE_MS = 5_000L

/** The pane a terminal shows, and the tab it is in. */
data class TerminalAt(val window: Long, val tab: Long, val pane: Long) {
    companion object {
        val Saver = listSaver<TerminalAt, Long>(
            save = { listOf(it.window, it.tab, it.pane) },
            restore = { TerminalAt(it[0], it[1], it[2]) },
        )
    }
}

/** What every terminal of the app shares. */
class Terminals(
    val link: NyxLink,
    val inside: TerminalLink,
    val settings: SettingsStore,
    /** For the pictures that go into them. */
    val outbox: Outbox? = null,
    /** The pictures in them that were read. */
    val shots: ShotMemory = ShotMemory(),
) {
    /** A text on its way to the agent of a pane, which has to open first. */
    internal var handover by mutableStateOf<Handover?>(null)

    /** It is for the agent that has [pane] in this [run] of NyX. */
    internal data class Handover(val pane: Long, val text: String, val run: Int)
}

/** What stands around a terminal, and so what it has to bring itself. */
enum class Around {
    /** Nothing: it has the screen for itself, with a bar, the panes and the keys. */
    Screen,

    /** The name of the tab is above it. It brings the panes to switch to and the keys. */
    Beside,

    /** It is one of several, or beside the conversation of its agent. It brings the keys. */
    Card,
}

/**
 * One pane of the Mac, to read and to type into. [onGo] leads to another one. [onConversation] is for the pane of
 * an agent: it leads to the other side of it.
 */
@Composable
fun TerminalScreen(
    at: TerminalAt,
    terminals: Terminals,
    onGo: (TerminalAt) -> Unit,
    onBack: () -> Unit,
    around: Around = Around.Screen,
    onConversation: (() -> Unit)? = null,
    onLook: (() -> Unit)? = null,
) {
    val link = terminals.link
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val place = remember(workspace, at) { workspace.place(at.tab, at.pane) }
    val scope = rememberCoroutineScope()

    val keyboard = WindowInsets.ime
    val density = LocalDensity.current
    var keepTyping by remember { mutableStateOf(false) }
    val go by rememberUpdatedState(onGo)
    val here by rememberUpdatedState(at)
    fun goTo(pane: Long, tab: Long = here.tab) {
        keepTyping = keyboard.getBottom(density) > 0
        go(here.copy(tab = tab, pane = pane))
    }

    /** Waits for a pane that is not there yet, and goes to it. */
    fun follow(change: () -> Unit) {
        val known = link.workspace.value.allPanes(at.window).map { it.second }.toSet()
        change()
        scope.launch {
            val added = withTimeoutOrNull(NEW_PANE_MS) {
                link.workspace.first { now -> now.allPanes(at.window).any { it.second !in known } }
                    .allPanes(at.window).first { it.second !in known }
            } ?: return@launch
            goTo(added.second, added.first)
        }
    }

    key(at.pane) {
        val session = remember { terminals.inside.open(at.pane) }
        val handed = terminals.handover?.takeIf { it.pane == at.pane }
        DisposableEffect(session) {
            onDispose {
                session.close()
                // Not some day when the pane is opened for something else.
                if (terminals.handover?.pane == at.pane) terminals.handover = null
            }
        }
        LaunchedEffect(handed) {
            if (handed == null) return@LaunchedEffect
            session.status.first { it == TermStatus.Live }
            if (link.run.isStill(handed.run)) session.paste(handed.text)
            terminals.handover = null
        }
        PaneTerminal(
            place = place,
            session = session,
            link = link,
            store = terminals.settings,
            outbox = terminals.outbox,
            shots = terminals.shots,
            around = around,
            startTyping = keepTyping,
            onBack = onBack,
            onConversation = onConversation,
            onLook = onLook,
            onPane = { goTo(it) },
            onNewTab = { follow { link.newTab(at.window) } },
            onSplit = { right -> follow { session.split(right) } },
            onSendToAgent = { agent, selected ->
                terminals.handover = Terminals.Handover(agent, selected, link.run.value.number)
                if (agent != at.pane) goTo(agent)
            },
        )
    }
}

@Composable
private fun PaneTerminal(
    place: TerminalPlace,
    session: TerminalSession,
    link: NyxLink,
    store: SettingsStore,
    outbox: Outbox?,
    shots: ShotMemory,
    around: Around,
    startTyping: Boolean,
    onBack: () -> Unit,
    onConversation: (() -> Unit)?,
    onLook: (() -> Unit)?,
    onPane: (Long) -> Unit,
    onNewTab: () -> Unit,
    onSplit: (right: Boolean) -> Unit,
    onSendToAgent: (agent: Long, text: String) -> Unit,
) {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val copied = stringResource(R.string.agent_terminal)
    val scope = rememberCoroutineScope()
    val settings by store.settings.collectAsStateWithLifecycle()
    val status by session.status.collectAsStateWithLifecycle()
    val terminal = remember { TerminalState(session, session.screen.value, PaneShots(shots, read = session::picture)) }
    var opened by remember { mutableStateOf<OpenedShots?>(null) }
    val pasting = rememberTerminalPictures(outbox, link, place.pane)
    val pasteCopied by rememberUpdatedState(pasting?.pasteCopied)
    val keys = remember {
        TerminalKeys(
            session,
            onPaste = {
                if (pasteCopied?.invoke() == true) terminal.toBottom() else scope.launch {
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
    // What was said is still to be read over when the phone was turned.
    var speaking by rememberSaveable { mutableStateOf(false) }
    val currentPlace by rememberUpdatedState(place)

    LaunchedEffect(Unit) { session.screen.collect { if (it != null) terminal.show(it) } }
    val features by link.features.collectAsStateWithLifecycle()
    val picturesComeLate = Feature.TerminalPictures in features.orEmpty() && status == TermStatus.Live
    LaunchedEffect(picturesComeLate) { if (picturesComeLate) terminal.readLatePictures() }
    val keepsSize = !session.canResize || settings.paneSize == PaneSize.KeepMac
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val width = widthOf(settings.paneTexts[place.pane], landscape).takeIf { keepsSize }
    SideEffect { terminal.keepsSize = keepsSize }
    if (!keepsSize) ReportSize(terminal, session, live = status == TermStatus.Live, pinching = pinching != null)
    BackHandler(terminal.selection != null) { terminal.selection = null }

    /** With what the person was [asked] about, by force. When something else runs by then they are asked again. */
    fun closePane(asked: Sheet.Close? = null) {
        scope.launch {
            val next = currentPlace.nextBest
            when (val answer = session.closePane(force = asked != null, asked?.running?.listed)) {
                CloseAnswer.Closed -> if (next != null) onPane(next) else onBack()
                is CloseAnswer.Running -> sheet = Sheet.Close(answer, changed = asked != null)
                CloseAnswer.Unreachable -> Unit
            }
        }
    }

    fun withSelection(use: suspend (String) -> Unit) {
        scope.launch {
            val text = terminal.selectedText()
            if (text == null) {
                Toast.makeText(context, R.string.terminal_not_all_read, Toast.LENGTH_LONG).show()
                return@launch
            }
            terminal.selection = null
            if (text.isNotEmpty()) use(text)
        }
    }

    TerminalFrame(
        FrameState(place, status, terminal, settings, keys.held, pinching, keys, startTyping, around, width, pasting?.state, opened != null),
        FrameActions(
            back = onBack,
            conversation = onConversation,
            look = onLook,
            picture = pasting?.choose,
            pictureAgain = { pasting?.pasting?.again() },
            pictureCancel = { pasting?.pasting?.cancel() },
            more = { sheet = Sheet.Panes },
            pane = onPane,
            retry = link::retry,
            newTab = onNewTab,
            closePane = { closePane() },
            key = { key, again -> keys.extra(key.action, again, onSpeak = { speaking = true }) },
            surface = SurfaceActions(
                pinch = { pinching = it },
                pinched = {
                    val size = pinching
                    if (size != null && keepsSize) store.choosePaneText(place.pane, PaneText(PaneText.Mode.Free, size))
                    if (size != null && !keepsSize) store.changeTerminal { it.copy(size = size) }
                    scope.launch {
                        delay(700)
                        if (pinching == size) pinching = null
                    }
                },
                otherWidth = { if (width != null) store.choosePaneText(place.pane, width.other()) },
                swipe = { step -> if (around != Around.Card) currentPlace.neighbour(step)?.let(onPane) },
            ),
            selection = SelectionActions(
                copy = { withSelection { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(copied, it))) } },
                sendToAgent = place.agent?.takeIf { status == TermStatus.Live }?.let { agent ->
                    { withSelection { onSendToAgent(agent.id, it) } }
                },
                selectAll = terminal::selectAll,
            ),
            openPicture = { opened = OpenedShots(terminal.pictures.toOpen(), it.id) },
        ),
    )

    when (val open = sheet) {
        null -> Unit
        Sheet.Panes -> PanesSheet(
            place = place,
            now = currentTime(place),
            enabled = status !is TermStatus.ReadOnly,
            actions = PaneActions(onPane, onSplit, onNewTab, { closePane() }),
            onDismiss = { sheet = null },
        )
        is Sheet.Close -> ClosePaneSheet(
            name = place.current?.name ?: stringResource(R.string.terminal_this_pane),
            command = open.running.command,
            changed = open.changed,
            onClose = { closePane(open) },
            onDismiss = { sheet = null },
        )
    }
    opened?.let { ShotViewer(it, session, shots, online = status !is TermStatus.ReadOnly) { opened = null } }
    if (speaking) VoiceSheet({ keys.type(it) }, { speaking = false }, hint = R.string.voice_say, command = true, ready = status == TermStatus.Live)
}

private sealed interface Sheet {
    data object Panes : Sheet
    data class Close(val running: CloseAnswer.Running, val changed: Boolean) : Sheet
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
