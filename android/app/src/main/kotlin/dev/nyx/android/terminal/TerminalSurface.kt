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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import dev.nyx.android.R
import dev.nyx.android.link.TermKey
import dev.nyx.android.settings.TerminalFont
import dev.nyx.android.settings.TerminalText
import dev.nyx.android.terminal.pictures.PicturePainter
import dev.nyx.android.terminal.pictures.Placed
import dev.nyx.android.terminal.pictures.anyBehind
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
    /** A picture among the text was tapped. */
    onPicture: ((Placed) -> Unit)? = null,
) {
    val font = rememberTermFont(textFont, textSize)
    val painter = remember(font, palette) { LinePainter(font, palette) }
    val resources = LocalContext.current.resources
    val picturePainter = remember(font, palette, resources) {
        PicturePainter(palette, font) { resources.getQuantityString(R.plurals.terminal_pictures_more, it, it) }
    }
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
    val onTap by rememberUpdatedState { at: Offset ->
        val picture = if (onPicture == null) null else state.pictures.at(at)
        when {
            state.selection != null -> state.selection = null
            picture != null -> onPicture?.invoke(picture)
            else -> type()
        }
    }

    val name = stringResource(R.string.agent_terminal)
    val typing = stringResource(R.string.terminal_type)
    val openPicture = stringResource(R.string.terminal_picture_open)
    Box(
        modifier
            .background(palette.background)
            .clipToBounds()
            .onSizeChanged { state.size = it }
            .semantics {
                contentDescription = name
                text = AnnotatedString(state.visibleText())
                onClick(if (sink == null) null else typing) { type(); true }
                if (onPicture != null) {
                    // The others come into reach by scrolling, or from one that is open.
                    customActions = state.pictures.inView.take(MOST_ACTIONS).mapIndexed { index, picture ->
                        CustomAccessibilityAction(openPicture.format(index + 1)) { onPicture(picture); true }
                    }
                }
            }
            .focusRequester(keyboard.focus)
            .terminalInput(sink ?: NoSink, enabled = sink != null, keyboard)
            .focusable()
            .scrollable(rememberScrollableState(state::scrollBy), Orientation.Vertical)
            .pointerInput(state) { detectTapGestures { onTap(it) } }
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
            val pictures = state.pictures.near
            val cols = state.screen?.cols ?: 0
            val width = size.width.toInt()
            translate(left = -view.pan.roundToInt().toFloat()) { drawIntoCanvas { canvas ->
                val behind = pictures.anyBehind()
                for (number in view.visible) {
                    val pieces = state.pieces(number)
                    val selected = selection?.columns(number, pieces.usedCells())
                    if (behind) painter.drawBehind(canvas.nativeCanvas, pieces, top(number), selected)
                    else painter.drawLine(canvas.nativeCanvas, pieces, top(number), selected)
                }
                if (behind) {
                    picturePainter.draw(canvas.nativeCanvas, pictures, state.shots, view, width, cols, behind = true)
                    for (number in view.visible) painter.drawText(canvas.nativeCanvas, state.pieces(number), top(number))
                }
                if (pictures.isNotEmpty()) picturePainter.draw(canvas.nativeCanvas, pictures, state.shots, view, width, cols, behind = false)
                val leftOut = state.pictures.leftOut
                for (index in leftOut.indices) picturePainter.drawHint(canvas.nativeCanvas, leftOut[index], view, width)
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

/** With more, the app ends as soon as a screen reader, or a password manager, looks at the terminal. */
private const val MOST_ACTIONS = 31

/** For a screen reader: the lines in view. */
private fun TerminalState.visibleText(): String =
    viewport?.visible?.joinToString("\n") { line -> pieces(line).joinToString("") { it.text }.trimEnd() }.orEmpty()
