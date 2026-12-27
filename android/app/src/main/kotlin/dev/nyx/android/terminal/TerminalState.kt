package dev.nyx.android.terminal

import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.structuralEqualityPolicy
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.terminal.pictures.InlaidPictures
import dev.nyx.android.terminal.pictures.PaneShots
import kotlin.math.ceil
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first

/** What the surface of one pane shows: its screen, how far it is scrolled, and what is selected. */
@Stable
class TerminalState(
    private val session: TerminalSession?,
    screen: TermScreen? = null,
    /** Null when it shows no pictures. */
    val shots: PaneShots? = null,
) {
    var screen by mutableStateOf(screen)
        private set
    private var _size by mutableStateOf(IntSize.Zero)
    var size: IntSize
        get() = _size
        set(new) {
            _size = new
            settleSideways()
        }

    private var _grid by mutableStateOf<Grid?>(null)

    /** With another size of the text, the same columns and lines stay in view. */
    var grid: Grid?
        get() = _grid
        set(new) {
            val old = _grid
            if (old == new) return
            _grid = new
            if (old != null && new != null) {
                pan *= new.cellWidth / old.cellWidth
                scroll *= new.cellHeight / old.cellHeight
            }
            settleSideways()
        }
    var scroll by mutableFloatStateOf(0f)
        private set
    var selection by mutableStateOf<Selection?>(null)

    /** The pane keeps the size it has on the Mac, so its lines may be longer than the view is wide. */
    var keepsSize by mutableStateOf(false)
    private var pan by mutableFloatStateOf(0f)

    /** The view goes sideways with the cursor, until a finger moves it. */
    private var withCursor = true

    private val scrollback = Scrollback()

    /** Changes when lines were read, for those who draw them. */
    private var read by mutableIntStateOf(0)

    /** The placed characters of the lines seen last. Most lines are the same from one screen to the next. */
    private val pieces = object : LinkedHashMap<TermLine, List<Piece>>(64, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<TermLine, List<Piece>>) = size > MOST_PLACED
    }

    val viewport: Viewport? by derivedStateOf {
        val screen = this.screen ?: return@derivedStateOf null
        val grid = this.grid ?: return@derivedStateOf null
        if (size.height == 0) return@derivedStateOf null
        val used = usedRows(screen)
        Viewport(grid, size.height, screen.top, screen.historySize, used, scroll, pan, full = used >= screen.rows)
    }

    private val visible: LongRange by derivedStateOf(structuralEqualityPolicy()) { viewport?.visible ?: LongRange.EMPTY }

    /** The lines in view, for a screen reader. Put together only when others come into view, and not while they move. */
    val visibleText: String by derivedStateOf {
        visible.joinToString("\n") { line -> pieces(line).joinToString("") { it.text }.trimEnd() }
    }

    val scrolledUp: Boolean by derivedStateOf { scroll > (grid?.cellHeight ?: 0f) / 2 }

    fun show(new: TermScreen) {
        val old = screen
        if (old != null) {
            val renumbered = scrollback.moved(old, new)
            if (renumbered) {
                selection = null
            } else {
                val height = grid?.cellHeight ?: 0f
                scroll = follow(scroll, old.top, new.top, height, hold = selection != null)
            }
        }
        screen = new
        scroll = scroll.coerceAtMost(viewport?.maxScroll ?: 0f)
        pan = pan.coerceAtMost(maxPan())
        if (withCursor) showCursor()
        // Lines the history has dropped cannot stay selected.
        selection?.let { if (it.start.line < new.top - new.historySize) selection = null }
    }

    /** Moves the text down by [delta] pixels and returns how much of it was possible. */
    fun scrollBy(delta: Float): Float {
        val before = scroll
        scroll = (scroll + delta).coerceIn(0f, viewport?.maxScroll ?: 0f)
        return scroll - before
    }

    fun toBottom() {
        scroll = 0f
        withCursor = true
        showCursor()
    }

    private fun maxPan(): Float {
        val cols = screen?.cols ?: return 0f
        val grid = this.grid ?: return 0f
        return if (keepsSize) (cols * grid.cellWidth + 2 * grid.sidePadding - size.width).coerceAtLeast(0f) else 0f
    }

    /** Moves the text to the right by [delta] pixels and returns how much of it was possible. */
    fun panBy(delta: Float): Float {
        val before = pan
        pan = (pan - delta).coerceIn(0f, maxPan())
        if (pan != before) withCursor = false
        return before - pan
    }

    /** How far the lines go on past the right edge, in pixels. */
    val beyond: Float get() = (maxPan() - pan).coerceAtLeast(0f)

    private fun settleSideways() {
        pan = pan.coerceAtMost(maxPan())
        if (withCursor) showCursor()
    }

    private fun showCursor() {
        val cursor = screen?.cursor ?: return
        val grid = this.grid ?: return
        val left = cursor.col * grid.cellWidth
        // What stands at the very edge fades out there, so a few columns after the cursor come along.
        val right = left + (1 + AFTER_CURSOR) * grid.cellWidth + 2 * grid.sidePadding - size.width
        if (!cursor.visible) return
        // Back from the end of a long line, all that fits before the cursor comes into view again, and not only the
        // cursor at the very edge with half a letter beside it.
        if (pan < right || pan > left - AFTER_CURSOR * grid.cellWidth) {
            pan = (ceil(right / grid.cellWidth - 0.01f) * grid.cellWidth).coerceAtMost(left)
        }
        pan = pan.coerceIn(0f, maxPan())
    }

    fun line(number: Long): TermLine? {
        val screen = this.screen ?: return null
        if (number >= screen.top) return screen.lines.getOrNull((number - screen.top).toInt())
        read
        return scrollback[number]
    }

    fun pieces(number: Long): List<Piece> =
        line(number)?.let { line -> pieces.getOrPut(line) { line.pieces() } }.orEmpty()

    /** Reads the lines that come into view, for as long as the terminal is shown. */
    suspend fun readHistory() {
        val session = this.session ?: return
        snapshotFlow {
            // Another one each time, so that the same lines are asked for again when they did not come.
            val turn = read
            val view = viewport ?: return@snapshotFlow null
            // Half a page ahead, so that a slow scroll never meets a gap.
            val ahead = maxOf(view.oldest, view.visible.first - Scrollback.PAGE / 2)
            scrollback.missing(ahead..minOf(view.visible.last, view.top - 1))?.let { Triple(it, screen?.cols, turn) }
        }.filterNotNull().collect { (before, cols) ->
            val lines = session.history(before, Scrollback.PAGE)
            if (lines == null) {
                // They are still to come: once the Mac is back, or after a moment when it is only slow.
                session.status.first { it == TermStatus.Live }
                delay(AGAIN_MS)
            } else if (screen?.cols == cols) {
                scrollback.add(before, Scrollback.PAGE, lines)
            }
            read++
        }
    }

    /** Reads what has just left the screen once more, for the pictures that the Mac was still decoding then. */
    suspend fun readLatePictures() {
        val session = this.session ?: return
        while (true) {
            snapshotFlow { read; scrollback.hasFresh }.first { it }
            delay(LATE_MS)
            val cols = screen?.cols
            val lines = scrollback.takeFresh()
            val count = (lines.last - lines.first + 1).toInt()
            if (count <= 0) continue
            val now = session.history(lines.last + 1, count) ?: continue
            if (screen?.cols != cols || now.lines.size < count) continue
            scrollback.add(lines.last + 1, count, now)
            read++
        }
    }

    val pictures = InlaidPictures(this, scrollback) { read }

    fun spotAt(position: Offset): Spot? {
        val view = viewport ?: return null
        val last = maxOf(view.top + view.used - 1, view.oldest)
        val line = view.lineAt(position.y).coerceIn(view.oldest, last)
        val col = ((position.x + view.pan - view.grid.sidePadding) / view.grid.cellWidth).toInt()
        return Spot(line, col.coerceIn(0, (screen?.cols ?: 1) - 1))
    }

    fun wordAt(position: Offset): Selection? = spotAt(position)?.let { wordAt(it, pieces(it.line)) }

    fun selectAll() {
        val view = viewport ?: return
        val last = view.top + view.used - 1
        selection = Selection(Spot(view.oldest, 0), Spot(last, maxOf(1, pieces(last).usedCells())))
    }

    /** The selected text. What has never been in view is read first. Null when not all of that came. */
    suspend fun selectedText(): String? {
        val selected = selection ?: return ""
        val top = screen?.top ?: return ""
        val lines = HashMap<Long, TermLine>()
        for (number in selected.lines) line(number)?.let { lines[number] = it }
        var before = minOf(selected.end.line + 1, top)
        while (session != null && before > selected.start.line) {
            if (before - 1 in lines) {
                before--
                continue
            }
            val read = session.history(before, Scrollback.PAGE)?.lines.orEmpty()
            if (read.isEmpty()) break
            read.forEachIndexed { index, line -> lines[before - read.size + index] = line }
            before -= read.size
        }
        // What the history has dropped meanwhile is not to be had any more.
        val oldest = screen?.let { it.top - it.historySize } ?: 0
        if (session != null && before > maxOf(selected.start.line, oldest)) return null
        return selected.text { number -> lines[number]?.let { ReadLine(it.pieces(), it.wrapped) } }
    }

    private companion object {
        const val MOST_PLACED = 600
        const val AFTER_CURSOR = 4
        const val AGAIN_MS = 2_000L

        /** No picture takes the Mac as long as this. */
        const val LATE_MS = 4_000L
    }
}

/** The rows down to the last one with text or a picture on it, or to the cursor. */
internal fun usedRows(screen: TermScreen): Int {
    val text = screen.lines.indexOfLast { line -> line.runs.any { it.text.isNotBlank() || it.inverse } } + 1
    val pictures = screen.pictures.maxOfOrNull { picture -> picture.clip?.let { it.row + it.rows } ?: (picture.row + picture.rows) } ?: 0
    return maxOf(text, pictures.coerceAtMost(screen.rows), if (screen.cursor.visible) screen.cursor.row + 1 else 0).coerceAtLeast(1)
}
