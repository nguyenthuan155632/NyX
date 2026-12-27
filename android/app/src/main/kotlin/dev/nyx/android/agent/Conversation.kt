package dev.nyx.android.agent

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step

// How the conversation stands on the screen and what follows its end. Pure functions.

/** Steps stand close together; a command, whose output may show, stands apart from what was read and edited. */
fun closeTogether(above: AgentItem?, below: AgentItem?): Boolean =
    above is Step && below is Step && (above.kind == Step.Kind.Run) == (below.kind == Step.Kind.Run)

/** Where the last rows of a list are. The offsets are in pixels, down from the top of what is seen. */
data class ListEnd(val rows: Int, val lastSeen: Int, val lastBottom: Int, val viewBottom: Int)

/** Whether the end of the list is in view. A few pixels, up to [slack], still count as the end. */
fun atEnd(end: ListEnd, slack: Int): Boolean =
    end.rows == 0 || (end.lastSeen >= end.rows - 1 && end.lastBottom <= end.viewBottom + slack)

/** Whether the list keeps to its end after a scroll. New rows do not count: only the person lets go of the end. */
fun staysPinned(pinned: Boolean, atEnd: Boolean, scrolling: Boolean): Boolean = when {
    atEnd -> true
    scrolling -> false
    else -> pinned
}

/**
 * Changes when there is something new to read at the end: an item, more words in the last one, another activity.
 * The detail of a step does not count, since the person asked for that.
 */
fun newest(items: List<AgentItem>, activity: String?): Any =
    Triple(items.size, items.lastOrNull().let { if (it is Step) it.copy(detail = null) else it }, activity)

/** Whether something came after the item that was the last one when the end was in view. */
fun hasNews(items: List<AgentItem>, lastRead: String?): Boolean =
    lastRead != null && items.isNotEmpty() && items.last().id != lastRead
