package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.WideFrom
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermStatus

/** Everything the frame around the terminal can ask for. */
class FrameActions(
    val back: () -> Unit = {},
    val more: () -> Unit = {},
    val pane: (Long) -> Unit = {},
    val retry: () -> Unit = {},
    val newTab: () -> Unit = {},
    val closePane: () -> Unit = {},
    val startAgain: () -> Unit = {},
    val key: (ExtraKey) -> Unit = {},
    val surface: SurfaceActions = SurfaceActions(),
    val selection: SelectionActions = SelectionActions({}, {}, {}),
)

/** What the frame shows. [pinching] is the text size while two fingers change it. */
class FrameState(
    val place: TerminalPlace,
    val status: TermStatus,
    val terminal: TerminalState,
    val settings: TerminalSettings,
    val held: HeldKeys = HeldKeys(),
    val pinching: Float? = null,
    val sink: KeySink? = null,
    /** The keyboard was up when the pane was switched, and comes back for this one. */
    val startTyping: Boolean = false,
)

/** The terminal with its bar above and the panes and keys below, or with the bar and the panes at its side. */
@Composable
fun TerminalFrame(state: FrameState, actions: FrameActions) {
    val palette = palette(state.settings.colors)
    BoxWithConstraints(Modifier.fillMaxSize().background(Nyx.colors.background)) {
        val wide = maxWidth >= WideFrom
        Row {
            if (wide) TerminalSide(state.place, actions.back, actions.pane, actions.more)
            Column(Modifier.weight(1f).fillMaxHeight()) {
                if (!wide) TerminalBar(state.place, actions.back, actions.more)
                Middle(state, palette, actions)
                if (!wide) FittingText { PaneStrip(state.place, actions.pane, actions.more) }
                val running = state.place.current?.let { it.kind == Pane.Kind.Command && it.state == Pane.State.Running }
                state.held.note(serverRuns = running == true)?.let { HeldNote(it) }
                val typing = state.status == TermStatus.Live && state.hasTerminal
                FittingText { ExtraKeys(state.settings.keys, state.held, typing, wide, actions.key) }
                // The keyboard, or the system bar when it is away.
                val below = WindowInsets.ime.union(WindowInsets.navigationBars).only(WindowInsetsSides.Bottom)
                Spacer(Modifier.fillMaxWidth().background(Nyx.colors.sunken).windowInsetsBottomHeight(below))
            }
        }
    }
}

/** Web pages and editors are panes too, but they have no terminal to show. */
val FrameState.hasTerminal: Boolean
    get() = place.current?.kind.let { it != Pane.Kind.Web && it != Pane.Kind.Editor }

@Composable
private fun ColumnScope.Middle(state: FrameState, palette: TermPalette, actions: FrameActions) {
    val otherPane = state.place.nextBest?.let { { actions.pane(it) } }
    if (!state.hasTerminal) {
        val what = if (state.place.current?.kind == Pane.Kind.Web) "a web page" else "an editor"
        return Fill { NoTerminalPage(palette, "This pane is $what", "You can see it in NyX on your Mac.", otherPane, null) }
    }
    when (val status = state.status) {
        TermStatus.Closed -> Fill {
            NoTerminalPage(palette, "This pane is gone", "It was closed on the Mac.", otherPane, actions.newTab)
        }
        TermStatus.Opening -> Fill { OpeningPage(palette) }
        TermStatus.Live -> Fill {
            // Asked this way, a new screen does not compose the page again.
            val empty by remember(state.terminal) { derivedStateOf { state.terminal.screen == null } }
            if (empty) OpeningPage(palette) else Surface(state, palette, actions, live = true)
        }
        is TermStatus.ReadOnly -> {
            OfflineBanner(status.since, actions.retry)
            Fill {
                Box(Modifier.fillMaxSize().background(palette.background)) {
                    Box(Modifier.alpha(0.65f)) { Surface(state, palette, actions, live = false) }
                }
            }
            ReadOnlyNote()
        }
        is TermStatus.Failed -> {
            Fill { Surface(state, palette, actions, live = false) }
            FailedPanel(actions.closePane, actions.startAgain)
        }
    }
}

@Composable
private fun ColumnScope.Fill(content: @Composable () -> Unit) {
    Box(Modifier.weight(1f).fillMaxWidth()) { content() }
}

@Composable
private fun Surface(state: FrameState, palette: TermPalette, actions: FrameActions, live: Boolean) {
    val terminal = state.terminal
    val textSize = state.pinching ?: state.settings.textSize
    Box(Modifier.fillMaxSize()) {
        TerminalSurface(
            state = terminal,
            palette = palette,
            textSize = textSize,
            showCursor = live,
            sink = state.sink.takeIf { live },
            startTyping = state.startTyping,
            actions = actions.surface,
            modifier = Modifier.fillMaxSize(),
        )
        SelectionOverlay(terminal, actions.selection)
        if (terminal.scrolledUp && terminal.selection == null) {
            ToBottomButton(terminal::toBottom, Modifier.align(Alignment.BottomEnd).padding(12.dp))
        }
        if (state.pinching != null) {
            val columns = terminal.grid?.fit(terminal.size.width, terminal.size.height)?.cols ?: 0
            SizeIndicator(state.pinching, columns, Modifier.align(BiasAlignment(0f, -0.16f)))
        }
    }
}
