package dev.nyx.android.terminal

import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermScreen
import dev.nyx.android.terminal.pictures.LeftOut
import dev.nyx.android.terminal.pictures.Slice
import dev.nyx.android.terminal.pictures.at
import dev.nyx.android.terminal.pictures.slices

/** The lines above the screen that have been read so far, by their numbers. */
class Scrollback {
    private val lines = HashMap<Long, TermLine>()

    /** Lines as they last were on the screen, shown until the history has them. */
    private val leaving = HashMap<Long, TermLine>()

    /** What pictures show in the [lines] and in those [leaving], where there are any. */
    private val pictures = HashMap<Long, List<Slice>>()
    private val leavingPictures = HashMap<Long, List<Slice>>()

    /** From the first to the last that left the screen and was read since. */
    private var fresh = LongRange.EMPTY

    val hasFresh: Boolean get() = !fresh.isEmpty()

    /**
     * The lines that were read so soon after they had left the screen that the Mac may not have told all their pictures: one
     * that it has yet to decode comes with a later screen, and they are in none. At most the last [PAGE] of them, once.
     */
    fun takeFresh(): LongRange {
        val lines = maxOf(fresh.first, fresh.last - PAGE + 1, end)..fresh.last
        fresh = LongRange.EMPTY
        return lines
    }

    /** No line below this number could be had. */
    private var end = Long.MIN_VALUE

    operator fun get(line: Long): TermLine? = lines[line] ?: leaving[line]

    fun pictures(line: Long): List<Slice> = (if (line in lines) pictures[line] else leavingPictures[line]).orEmpty()

    /** Where the Mac did not tell of all pictures, by the lines that each is in. */
    private val leftOut = HashMap<Long, LeftOut>()

    fun leftOut(line: Long): LeftOut? = leftOut[line]

    val hasPictures: Boolean get() = pictures.isNotEmpty() || leavingPictures.isNotEmpty()

    val pictureIds: Set<String>
        get() = buildSet { for (known in listOf(pictures, leavingPictures)) known.values.forEach { all -> all.forEach { add(it.placed.id) } } }

    /** The screen went from [old] to [new]. True when the numbers of the lines mean something else now. */
    fun moved(old: TermScreen, new: TermScreen): Boolean {
        if (new.cols != old.cols || new.top < old.top) {
            forget()
            return true
        }
        val gone = (new.top - old.top).coerceAtMost(old.lines.size.toLong()).toInt()
        for (row in 0 until gone) leaving[old.top + row] = old.lines[row]
        // Below the last line of a screen there can still be pictures.
        leavingPictures += slices(old.pictures, old.top, (new.top - old.top).coerceAtMost(old.rows.toLong()).toInt())
        if (leaving.size > MOST_LEAVING) {
            leaving.keys.retainAll { it >= new.top - MOST_LEAVING / 2 }
            leavingPictures.keys.retainAll { it >= new.top - MOST_LEAVING / 2 }
        }
        if (lines.size > MOST_LINES) {
            lines.keys.retainAll { it >= new.top - MOST_LINES / 2 }
            pictures.keys.retainAll { it >= new.top - MOST_LINES / 2 }
        }
        // What the Mac does not keep any more, it does not send either.
        val oldest = new.top - new.historySize
        if (hasPictures) for (known in listOf(pictures, leavingPictures, leftOut)) known.keys.retainAll { it >= oldest }
        return false
    }

    fun add(before: Long, count: Int, read: TermHistory) {
        val first = before - read.lines.size
        val shown = slices(read.pictures, first, read.lines.size)
        read.lines.forEachIndexed { index, line ->
            val number = first + index
            lines[number] = line
            if (leaving.remove(number) != null) fresh = if (fresh.isEmpty()) number..number else minOf(fresh.first, number)..maxOf(fresh.last, number)
            leavingPictures.remove(number)
            val here = shown[number]
            if (here == null) pictures.remove(number) else pictures[number] = here
            leftOut.remove(number)
        }
        read.picturesLeftOut?.at(first)?.let { leftOut[it.line] = it }
        if (read.lines.size < count) end = maxOf(end, first)
    }

    /** The number just above which lines have to be read next, to show those of [range]. Null when all are there. */
    fun missing(range: LongRange): Long? {
        val last = range.reversed().firstOrNull { it >= end && it !in lines } ?: return null
        return last + 1
    }

    fun forget() {
        lines.clear()
        leaving.clear()
        pictures.clear()
        leavingPictures.clear()
        leftOut.clear()
        fresh = LongRange.EMPTY
        end = Long.MIN_VALUE
    }

    companion object {
        /** How many lines are read at once. */
        const val PAGE = 200
        private const val MOST_LINES = 8_000
        private const val MOST_LEAVING = 800
    }
}
