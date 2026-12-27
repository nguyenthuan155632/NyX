package dev.nyx.android.terminal

import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermScreen

/** The lines above the screen that have been read so far, by their numbers. */
class Scrollback {
    private val lines = HashMap<Long, TermLine>()

    /** Lines as they last were on the screen, shown until the history has them. */
    private val leaving = HashMap<Long, TermLine>()

    /** No line below this number could be had. */
    private var end = Long.MIN_VALUE

    operator fun get(line: Long): TermLine? = lines[line] ?: leaving[line]

    /** The screen went from [old] to [new]. True when the numbers of the lines mean something else now. */
    fun moved(old: TermScreen, new: TermScreen): Boolean {
        if (new.cols != old.cols || new.top < old.top) {
            forget()
            return true
        }
        val gone = (new.top - old.top).coerceAtMost(old.lines.size.toLong()).toInt()
        for (row in 0 until gone) leaving[old.top + row] = old.lines[row]
        if (leaving.size > MOST_LEAVING) leaving.keys.retainAll { it >= new.top - MOST_LEAVING / 2 }
        if (lines.size > MOST_LINES) lines.keys.retainAll { it >= new.top - MOST_LINES / 2 }
        return false
    }

    fun add(before: Long, count: Int, read: List<TermLine>) {
        val first = before - read.size
        read.forEachIndexed { index, line ->
            lines[first + index] = line
            leaving.remove(first + index)
        }
        if (read.size < count) end = maxOf(end, first)
    }

    /** The number just above which lines have to be read next, to show those of [range]. Null when all are there. */
    fun missing(range: LongRange): Long? {
        val last = range.reversed().firstOrNull { it >= end && it !in lines } ?: return null
        return last + 1
    }

    fun forget() {
        lines.clear()
        leaving.clear()
        end = Long.MIN_VALUE
    }

    companion object {
        /** How many lines are read at once. */
        const val PAGE = 200
        private const val MOST_LINES = 8_000
        private const val MOST_LEAVING = 800
    }
}
