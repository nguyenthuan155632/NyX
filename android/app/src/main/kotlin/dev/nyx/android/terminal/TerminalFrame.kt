package dev.nyx.android.terminal

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.attach.PastingState
import dev.nyx.android.attach.PastingStrip
import dev.nyx.android.design.CappedFontScale
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.WideFrom
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermStatus
import dev.nyx.android.settings.Key
import dev.nyx.android.settings.PaneText
import dev.nyx.android.settings.Settings
import dev.nyx.android.settings.TerminalText
import dev.nyx.android.terminal.pictures.Placed
import dev.nyx.android.words.rememberWords
import kotlin.math.roundToInt

/** Everything the frame around the terminal can ask for. */
class FrameActions(
    val back: () -> Unit = {},
    /** To the conversation of the agent in this pane. Null when it has none to show. */
    val conversation: (() -> Unit)? = null,
    val more: () -> Unit = {},
    /** To a picture of the page beside this pane, or of its window. */
    val look: (() -> Unit)? = null,
    /** Asks for a picture to send. Null while the Mac takes none. */
    val picture: (() -> Unit)? = null,
    val pictureAgain: () -> Unit = {},
    val pictureCancel: () -> Unit = {},
    val pane: (Long) -> Unit = {},
    val retry: () -> Unit = {},
    val newTab: () -> Unit = {},
    val closePane: () -> Unit = {},
    val key: (Key, again: Boolean) -> Unit = { _, _ -> },
    val surface: SurfaceActions = SurfaceActions(),
    val selection: SelectionActions = SelectionActions({}, {}, {}),
    /** Shows a picture of the terminal with the screen for itself. */
    val openPicture: ((Placed) -> Unit)? = null,
)

/** What the frame shows. [pinching] is the text size while two fingers change it. */
class FrameState(
    val place: TerminalPlace,
    val status: TermStatus,
    val terminal: TerminalState,
    val settings: Settings,
    val held: HeldKeys = HeldKeys(),
    val pinching: Float? = null,
    val sink: KeySink? = null,
    /** The keyboard was up when the pane was switched, and comes back for this one. */
    val startTyping: Boolean = false,
    val around: Around = Around.Screen,
    /** How large the text is of a pane that keeps the size it has on the Mac. Null when the pane takes that of the phone. */
    val width: PaneText? = null,
    /** A picture on its way into it. */
    val pasting: PastingState? = null,
    /** A picture of the terminal covers it. */
    val pictureOpen: Boolean = false,
)

/** The terminal with its bar above and the panes and keys below, or with the bar and the panes at its side. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TerminalFrame(state: FrameState, actions: FrameActions) {
    val palette = palette(state.settings.terminal.colours)
    // What is under the terminal, such as the destinations or another pane, in pixels.
    var below by remember { mutableIntStateOf(0) }
    // A card has a ground that is not that of the app.
    val ground = if (state.around == Around.Card) Modifier.background(Nyx.colors.background) else Modifier
    BoxWithConstraints(
        Modifier.fillMaxSize().then(ground).onGloballyPositioned {
            below = (it.findRootCoordinates().size.height - it.boundsInRoot().bottom).roundToInt()
        },
    ) {
        val wide = maxWidth >= WideFrom
        val alone = state.around == Around.Screen
        val widthButton: @Composable () -> Unit = {
            if (state.width != null && state.hasTerminal) WidthButton(state.width, actions.surface.otherWidth)
        }
        val keyboard = remember { TerminalKeyboard(starts = state.startTyping, alone = state.around == Around.Screen) }
        val typing = WindowInsets.isImeVisible
        BackHandler(typing, keyboard::hide)
        Row {
            if (alone && wide) TerminalSide(state.place, actions, widthButton)
            Column(Modifier.weight(1f).fillMaxHeight()) {
                if (alone && !wide) TerminalBar(state.place, state.status, actions)
                Middle(state, palette, actions, keyboard)
                if (state.around == Around.Beside || alone && !wide) CappedFontScale { PaneStrip(state.place, actions.pane, actions.more, widthButton) }
                val running = state.place.current?.let { it.kind == Pane.Kind.Command && it.state == Pane.State.Running }
                state.held.note(serverRuns = running == true, rememberWords())?.let { HeldNote(it) }
                val live = state.status == TermStatus.Live && state.hasTerminal
                CappedFontScale {
                    if (state.pasting != null) PastingStrip(state.pasting, actions.pictureAgain, actions.pictureCancel)
                    ExtraKeys(
                        state.settings.keyRow,
                        state.held,
                        live,
                        wide,
                        end = { height ->
                            EndKeys(height, actions.picture?.let { choose -> { keyboard.hide(); choose() } }, live) { left ->
                                KeyboardKey(typing, left, live || typing) { if (typing) keyboard.hide() else keyboard.show() }
                            }
                        },
                        onKey = actions.key,
                    )
                }
                // The keyboard, or the system bar when it is away, as far as they cover the terminal.
                val covering = WindowInsets.ime.union(WindowInsets.navigationBars)
                Spacer(Modifier.background(Nyx.colors.sunken).fillMaxWidth().tall { covering.getBottom(it) - below })
            }
        }
    }
}

/** As high as [height] says, in pixels. It is asked while measuring, so a keyboard that slides in composes nothing again. */
private fun Modifier.tall(height: (Density) -> Int) = layout { measurable, room ->
    val placed = measurable.measure(Constraints.fixed(room.maxWidth, height(this).coerceAtLeast(0)))
    layout(placed.width, placed.height) { placed.place(0, 0) }
}

/** Web pages and editors are panes too, but they have no terminal to show. */
val FrameState.hasTerminal: Boolean
    get() = place.current?.kind.let { it != Pane.Kind.Web && it != Pane.Kind.Editor }

@Composable
private fun ColumnScope.Middle(state: FrameState, palette: TermPalette, actions: FrameActions, keyboard: TerminalKeyboard) {
    val otherPane = state.place.nextBest?.takeIf { state.around != Around.Card }?.let { { actions.pane(it) } }
    if (!state.hasTerminal) {
        val web = state.place.current?.kind == Pane.Kind.Web
        val what = stringResource(if (web) R.string.terminal_is_web else R.string.terminal_is_editor)
        val where = stringResource(if (web && actions.look != null) R.string.terminal_look_at_page else R.string.terminal_on_mac)
        return Fill { NoTerminalPage(palette, what, where, otherPane, null) }
    }
    // Asked this way, a new screen does not compose the page again.
    val empty by remember(state.terminal) { derivedStateOf { state.terminal.screen == null } }
    when (val status = state.status) {
        TermStatus.Closed -> Fill {
            NoTerminalPage(
                palette,
                stringResource(R.string.terminal_gone),
                stringResource(R.string.terminal_gone_text),
                otherPane,
                actions.newTab,
            )
        }
        TermStatus.Opening -> Fill { OpeningPage(palette) }
        TermStatus.Live -> Fill {
            if (empty) OpeningPage(palette) else Surface(state, palette, actions, keyboard, live = true)
        }
        is TermStatus.ReadOnly -> if (empty) {
            // Opened after the Mac had gone: there is nothing it was like before.
            OfflineBanner(stringResource(R.string.home_offline), actions.retry)
            Fill {
                NoTerminalPage(palette, stringResource(R.string.terminal_unread), stringResource(R.string.terminal_unread_text), null, null)
            }
        } else {
            OfflineBanner(status.since, actions.retry)
            Fill {
                Box(Modifier.fillMaxSize().background(palette.background)) {
                    Box(Modifier.alpha(0.65f)) { Surface(state, palette, actions, keyboard, live = false) }
                }
            }
            ReadOnlyNote()
        }
        is TermStatus.Failed -> {
            Fill { Surface(state, palette, actions, keyboard, live = false) }
            FailedPanel(actions.closePane, actions.newTab)
        }
    }
}

@Composable
private fun ColumnScope.Fill(content: @Composable () -> Unit) {
    Box(Modifier.weight(1f).fillMaxWidth()) { content() }
}

@Composable
private fun Surface(state: FrameState, palette: TermPalette, actions: FrameActions, keyboard: TerminalKeyboard, live: Boolean) {
    val terminal = state.terminal
    val textSize = state.pinching ?: state.textSize()
    // While they are seen larger, the Mac has enough to do with those.
    val reads = state.status !is TermStatus.ReadOnly && !state.pictureOpen
    LaunchedEffect(terminal, reads) { if (reads) terminal.shots?.follow(terminal.pictures) }
    Box(Modifier.fillMaxSize()) {
        TerminalSurface(
            state = terminal,
            palette = palette,
            textFont = state.settings.terminal.font,
            textSize = textSize,
            showCursor = live,
            sink = state.sink.takeIf { live },
            keyboard = keyboard,
            actions = actions.surface,
            modifier = Modifier.fillMaxSize(),
            smallest = if (state.width == null) TerminalText.Smallest else FLOOR_SIZE,
            onPicture = actions.openPicture,
        )
        SelectionOverlay(terminal, actions.selection)
        if (terminal.scrolledUp && terminal.selection == null) {
            ToBottomButton(terminal::toBottom, Modifier.align(Alignment.BottomEnd).padding(12.dp))
        }
        // Such a terminal has no strip and no side that could hold the button.
        if (state.around == Around.Card && state.width != null && terminal.selection == null) {
            Box(Modifier.align(Alignment.TopEnd).padding(6.dp).background(Nyx.colors.card, CircleShape)) {
                WidthButton(state.width, actions.surface.otherWidth)
            }
        }
        if (state.pinching != null) {
            val columns = terminal.grid?.fit(terminal.size.width, terminal.size.height)?.cols ?: 0
            SizeIndicator(state.pinching, columns, Modifier.align(BiasAlignment(0f, -0.16f)))
        }
    }
}

/** The size of the text while no finger changes it. */
@Composable
private fun FrameState.textSize(): Float {
    val readable = settings.terminal.size
    if (width?.mode != PaneText.Mode.Fit) return width?.sizeWith(readable, readable) ?: readable
    val density = LocalDensity.current
    val font = rememberTermFont(settings.terminal.font, readable)
    // Read this way, new output does not compose the page again.
    val fitting by remember(terminal, font, density) {
        derivedStateOf {
            val room = terminal.size.width - 2 * font.grid.sidePadding
            fittingSize(terminal.screen?.cols ?: 0, room, font.advance, readable) { with(density) { it.toSp().value } }
        }
    }
    return width.sizeWith(readable, fitting)
}
