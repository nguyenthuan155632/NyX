package dev.nyx.android.terminal.pictures

import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.structuralEqualityPolicy
import androidx.compose.ui.geometry.Offset
import dev.nyx.android.terminal.Scrollback
import dev.nyx.android.terminal.TerminalState
import kotlin.math.floor

/** The pictures among the text of a terminal. [read] is asked so that lines of the [scrollback] that are new count. */
@Stable
class InlaidPictures(private val state: TerminalState, private val scrollback: Scrollback, private val read: () -> Int) : InView {
    private var block = LongRange.EMPTY

    /** The lines in view and some around them. They stay the same while the text moves by a few lines, and so does all that is made of them. */
    private val around: LongRange by derivedStateOf(structuralEqualityPolicy()) {
        val view = state.viewport ?: return@derivedStateOf LongRange.EMPTY
        val first = view.lineAt(0f)
        val last = view.lineAt(view.height - 1f)
        if (first < block.first || last > block.last || block.last - block.first > last - first + 3 * SPARE) {
            block = first - SPARE..last + SPARE
        }
        block
    }

    private val onScreen: Map<Long, List<Slice>> by derivedStateOf {
        state.screen?.let { slices(it.pictures, it.top, it.rows) }.orEmpty()
    }

    /** Those in view and near it, in the order in which they are drawn. */
    val near: List<Inlaid> by derivedStateOf {
        read()
        val top = state.screen?.top
        if (top == null || onScreen.isEmpty() && !scrollback.hasPictures) return@derivedStateOf emptyList()
        inlaidIn(around) { line -> if (line >= top) onScreen[line].orEmpty() else scrollback.pictures(line) }
    }

    /** The cells near the view from which on pictures are not told of. */
    val leftOut: List<LeftOut> by derivedStateOf {
        read()
        val screen = state.screen
        if (screen == null || !scrollback.hasPictures && screen.picturesLeftOut == null) return@derivedStateOf emptyList()
        around.mapNotNull { if (it < screen.top) scrollback.leftOut(it) else null } + listOfNotNull(screen.picturesLeftOut?.at(screen.top))
    }

    override fun listed(id: String): Long? = state.screen?.let { screen -> screen.revision.takeIf { screen.pictures.any { it.id == id } } }

    override val ids: Set<String> by derivedStateOf {
        read()
        val shown = state.screen?.pictures.orEmpty()
        if (shown.isEmpty() && !scrollback.hasPictures) emptySet() else scrollback.pictureIds + shown.map { it.id }
    }

    /** For what is asked beside drawing. */
    private val area = PictureArea()

    private inline fun each(use: (Inlaid) -> Unit) {
        val near = this.near
        if (near.isEmpty()) return
        val view = state.viewport ?: return
        val cols = state.screen?.cols ?: return
        val width = state.size.width
        for (index in near.indices) if (area.find(near[index], view, width, cols)) use(near[index])
    }

    override fun first(missing: (id: String, side: Int) -> Boolean): String? {
        each { if (missing(it.placed.id, area.side(it.placed))) return it.placed.id }
        return null
    }

    override fun side(id: String): Int {
        var side = 0
        each { if (it.placed.id == id) side = maxOf(side, area.side(it.placed)) }
        return side
    }

    /** The picture under a finger. One behind the text is not meant by it. */
    fun at(position: Offset): Placed? {
        val pan = state.viewport?.pan ?: return null
        var found: Placed? = null
        each { if (it.placed.z >= 0 && area.has(position.x + pan, position.y)) found = it.placed }
        return found
    }

    private val lines: LongRange by derivedStateOf(structuralEqualityPolicy()) {
        state.viewport?.let { it.lineAt(0f)..it.lineAt(it.height - 1f) } ?: LongRange.EMPTY
    }

    private val columns: IntRange by derivedStateOf(structuralEqualityPolicy()) {
        val view = state.viewport ?: return@derivedStateOf IntRange.EMPTY
        fun at(x: Float) = floor((view.pan + x - view.grid.sidePadding) / view.grid.cellWidth).toInt()
        at(0f)..at(state.size.width - 1f)
    }

    /** Those with a cell in view that can be opened, from the top. Like the text, they are looked for only when others may be. */
    val inView: List<Placed> by derivedStateOf {
        near.filter { it.placed.z >= 0 && it.first <= lines.last && it.last >= lines.first && it.placed.shown.isIn(columns) }
            .map { it.placed }.distinctBy { it.id }.inReadingOrder()
    }

    private fun Cells.isIn(columns: IntRange) = col <= columns.last && col + cols > columns.first

    /** All that are near, to go from one to the next. */
    fun toOpen(): List<Placed> = near.map { it.placed }.filter { it.z >= 0 }.distinctBy { it.id }.inReadingOrder()

    private fun List<Placed>.inReadingOrder() = sortedWith(compareBy({ it.shown.line }, { it.shown.col }))

    private companion object {
        const val SPARE = 48L
    }
}
