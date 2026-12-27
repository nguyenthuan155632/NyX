package dev.nyx.android.agent

import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import dev.nyx.android.link.AgentItem
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** Keeps a list at its end as it grows, until the person scrolls away from there. */
@Stable
class Follow(pinned: Boolean = true, lastRead: String? = null) {
    var pinned by mutableStateOf(pinned)
        internal set

    /** The end is out of view, so there is somewhere to go back to. */
    var isAway by mutableStateOf(false)
        internal set

    /** The item that was the last when the end was last in view. */
    var lastRead by mutableStateOf(lastRead)
        internal set

    /** The person opened something and reads it: what is new must not push it away. */
    fun letGo() {
        pinned = false
    }

    suspend fun toEnd(list: LazyListState, animated: Boolean = false) {
        val rows = list.layoutInfo.totalItemsCount
        if (animated && rows > 0) list.animateScrollToItem(rows - 1)
        // What has just been added may not be laid out yet: an index past the end means the last row, whatever it is.
        list.scrollToItem(PAST_THE_END)
        list.scrollBy(FAR)
        pinned = true
    }

    companion object {
        private const val PAST_THE_END = 1_000_000
        private const val FAR = 1_000_000f

        val Saver = listSaver<Follow, Any?>(
            save = { listOf(it.pinned, it.lastRead) },
            restore = { Follow(it[0] as Boolean, it[1] as String?) },
        )
    }
}

/** The state of the list and what follows its end. [extra] stands for rows below the items. */
@Composable
fun rememberFollow(items: List<AgentItem>, activity: String?, extra: Any?): Pair<LazyListState, Follow> {
    val list = rememberLazyListState()
    val follow = rememberSaveable(saver = Follow.Saver) { Follow() }
    val slack = with(LocalDensity.current) { 24.dp.roundToPx() }

    LaunchedEffect(list, slack) {
        snapshotFlow { atEnd(list.end(), slack) to list.isScrollInProgress }.collect { (atEnd, scrolling) ->
            follow.isAway = !atEnd
            follow.pinned = staysPinned(follow.pinned, atEnd, scrolling)
            // A row can grow after it was laid out, as when a long one gets its button or a picture comes.
            if (follow.pinned && !atEnd) launch { follow.toEnd(list) }
        }
    }

    val newest = remember(items, activity, extra) { newest(items, activity) to extra }
    LaunchedEffect(newest) { if (follow.pinned) follow.toEnd(list) }
    // The keyboard and the panel with the answers take room from below.
    LaunchedEffect(list) {
        snapshotFlow { list.layoutInfo.run { viewportSize.height to afterContentPadding } }.distinctUntilChanged().collect {
            // By itself: a finger that stops it must not end the watching.
            if (follow.pinned) launch { follow.toEnd(list) }
        }
    }
    LaunchedEffect(follow.pinned, items) { if (follow.pinned) follow.lastRead = items.lastOrNull()?.id }
    return list to follow
}

/** Moves the row with [key] up until it is whole, or its top is at the top. */
suspend fun LazyListState.reveal(key: Any) {
    // It is measured with what it now holds in the frame after this one.
    repeat(2) { withFrameNanos {} }
    val row = layoutInfo.visibleItemsInfo.find { it.key == key } ?: return
    val hidden = row.offset + row.size - (layoutInfo.viewportEndOffset - layoutInfo.afterContentPadding)
    if (hidden > 0) animateScrollBy(minOf(hidden, row.offset - layoutInfo.viewportStartOffset).toFloat())
}

/** Moves up what has the [key] until its row [at] of [rows], all of one height, is in view, with the next one. */
suspend fun LazyListState.revealRow(key: Any, at: Int, rows: Int) {
    repeat(2) { withFrameNanos {} }
    val item = layoutInfo.visibleItemsInfo.find { it.key == key } ?: return
    val bottom = item.offset + (item.size.toLong() * minOf(at + 2, rows) / rows).toInt()
    val hidden = bottom - (layoutInfo.viewportEndOffset - layoutInfo.afterContentPadding)
    if (hidden > 0) animateScrollBy(hidden.toFloat())
}

private fun LazyListState.end(): ListEnd {
    val info = layoutInfo
    val last = info.visibleItemsInfo.lastOrNull()
    return ListEnd(
        rows = info.totalItemsCount,
        lastSeen = last?.index ?: -1,
        lastBottom = last?.let { it.offset + it.size } ?: 0,
        viewBottom = info.viewportEndOffset - info.afterContentPadding,
    )
}
