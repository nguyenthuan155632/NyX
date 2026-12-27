package dev.nyx.android.terminal

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import dev.nyx.android.R
import dev.nyx.android.link.TermKey
import dev.nyx.android.settings.TerminalFont
import dev.nyx.android.settings.TerminalText
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

/** What the fingers can do on the terminal besides scrolling and selecting. */
class SurfaceActions(
    /** While two fingers change the text size. */
    val pinch: (size: Float) -> Unit = {},
    val pinched: () -> Unit = {},
    /** Two fingers tapped twice. */
    val otherWidth: () -> Unit = {},
    /** To the pane before (-1) or after (1) this one. */
    val swipe: (Int) -> Unit = {},
)

/** The cells of one pane. [sink] is null while nothing can be typed. */
@Composable
fun TerminalSurface(
    state: TerminalState,
    palette: TermPalette,
    textFont: TerminalFont,
    textSize: Float,
    showCursor: Boolean,
    sink: KeySink?,
    keyboard: TerminalKeyboard,
    actions: SurfaceActions,
    modifier: Modifier = Modifier,
    /** Where a pinch ends, in sp. */
    smallest: Float = TerminalText.Smallest,
) {
    val font = rememberTermFont(textFont, textSize)
    val painter = remember(font, palette) { LinePainter(font, palette) }
    SideEffect { state.grid = font.grid }
    LaunchedEffect(state) { state.readHistory() }

    val lit by cursorIsLit(state, showCursor)
    val currentActions by rememberUpdatedState(actions)
    val currentSize by rememberUpdatedState(textSize)
    val currentSmallest by rememberUpdatedState(smallest)
    val bar by sidewaysBar(state)
    val haptics = LocalHapticFeedback.current

    fun type() {
        if (sink != null) keyboard.show()
    }
    val canType = sink != null
    val attached = hasAttachedKeyboard()
    LaunchedEffect(keyboard, canType, attached) { if (canType) keyboard.start(attached) }
    val onTap by rememberUpdatedState { if (state.selection != null) state.selection = null else type() }

    val name = stringResource(R.string.agent_terminal)
    val typing = stringResource(R.string.terminal_type)
    Box(
        modifier
            .background(palette.background)
            .clipToBounds()
            .onSizeChanged { state.size = it }
            .semantics {
                contentDescription = name
                text = AnnotatedString(state.visibleText())
                onClick(if (sink == null) null else typing) { type(); true }
            }
            .focusRequester(keyboard.focus)
            .terminalInput(sink ?: NoSink, enabled = sink != null, keyboard)
            .focusable()
            .scrollable(rememberScrollableState(state::scrollBy), Orientation.Vertical)
            .pointerInput(state) { detectTapGestures { onTap() } }
            .pointerInput(state) { detectPaneSwipe(state::panBy) { currentActions.swipe(it) } }
            .pointerInput(state) {
                detectSelection(state) { haptics.performHapticFeedback(HapticFeedbackType.LongPress) }
            }
            .pointerInput(state) {
                detectPinch(
                    size = { currentSize },
                    smallest = { currentSmallest },
                    onPinch = { currentActions.pinch(it) },
                    onEnd = { currentActions.pinched() },
                    onDoubleTap = { currentActions.otherWidth() },
                )
            },
    ) {
        // Everything that changes often is read while drawing, so new output only draws again.
        Canvas(Modifier.fillMaxSize()) {
            val view = state.viewport ?: return@Canvas
            if (view.grid != font.grid) return@Canvas
            val selection = state.selection
            // On whole pixels, so that colours and frames meet without a seam wherever the text has been moved to.
            fun top(line: Long) = view.y(line).roundToInt().toFloat()
            translate(left = -view.pan.roundToInt().toFloat()) { drawIntoCanvas { canvas ->
                for (number in view.visible) {
                    val pieces = state.pieces(number)
                    val selected = selection?.columns(number, pieces.usedCells())
                    painter.drawLine(canvas.nativeCanvas, pieces, top(number), selected)
                }
                val cursor = state.screen?.cursor ?: return@drawIntoCanvas
                if (showCursor && cursor.visible && lit) {
                    val line = view.top + cursor.row
                    painter.drawCursor(canvas.nativeCanvas, cursor, state.pieces(line), top(line))
                }
            } }
            drawEdges(view.pan, state.beyond, palette.background)
            drawSidewaysBar(view.pan, state.beyond, palette.faint, bar)
        }
    }
}

private object NoSink : KeySink {
    override fun type(text: String) = false
    override fun press(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) = Unit
    override fun paste() = Unit
}

/** The cursor stays lit while it moves and blinks once it rests. */
@Composable
private fun cursorIsLit(state: TerminalState, shown: Boolean): State<Boolean> {
    val lit = remember { mutableStateOf(true) }
    LaunchedEffect(state, shown) {
        snapshotFlow { state.screen?.cursor }.collectLatest { cursor ->
            lit.value = true
            while (shown && cursor?.blinking == true) {
                delay(BLINK_MS)
                lit.value = !lit.value
            }
        }
    }
    return lit
}

private const val BLINK_MS = 560L

/** For a screen reader: the lines in view. */
private fun TerminalState.visibleText(): String =
    viewport?.visible?.joinToString("\n") { line -> pieces(line).joinToString("") { it.text }.trimEnd() }.orEmpty()
