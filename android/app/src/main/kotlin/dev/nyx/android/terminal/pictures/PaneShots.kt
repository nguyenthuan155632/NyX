package dev.nyx.android.terminal.pictures

import android.graphics.Bitmap
import android.os.SystemClock
import android.util.LruCache
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.graphics.asAndroidBitmap
import dev.nyx.android.agent.pictures.decode
import dev.nyx.android.link.TermShot
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The pictures of all terminals that are at hand. One that was not drawn for the longest time goes first. */
class ShotMemory(bytes: Int = MEMORY) {
    /** [side] is what was asked for. */
    class Kept(val bitmap: Bitmap, val side: Int)

    private val kept = object : LruCache<String, Kept>(bytes) {
        override fun sizeOf(key: String, value: Kept) = value.bitmap.allocationByteCount
    }

    operator fun get(id: String): Kept? = kept[id]

    fun put(id: String, picture: Kept) {
        kept.put(id, picture)
    }

    fun drop(id: String) {
        kept.remove(id)
    }

    private companion object {
        const val MEMORY = 48 * 1024 * 1024
    }
}

/** What is in view of a terminal, asked while it scrolls. */
interface InView {
    /** The first picture in view of which [missing] says that it has to be read for a place of this size. */
    fun first(missing: (id: String, side: Int) -> Boolean): String?

    /** The revision of the screen when it has this picture. */
    fun listed(id: String): Long?

    /** The longest side that a picture is shown with, or 0 when it is out of view. */
    fun side(id: String): Int

    /** All that there are in the terminal as far as it is known, also out of view. */
    val ids: Set<String>
}

/**
 * The pictures of one terminal, which are read as they come into view: a few at a time, and once more when the text
 * became much larger. Everything but the decoding is on the main thread.
 */
@Stable
class PaneShots(
    private val memory: ShotMemory = ShotMemory(),
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val now: () -> Long = SystemClock::uptimeMillis,
    private val read: suspend (id: String, maxSide: Int) -> TermShot,
) {
    /** Changes when something below did, for those who draw. */
    private var news by mutableIntStateOf(0)
    private val underway = HashSet<String>()

    /** How often each could not be read, one after the other. */
    private val failures = HashMap<String, Int>()

    /** Failed just now. */
    private val resting = HashSet<String>()

    /** The Mac does not have these any more, which it said while a screen of this revision was there. */
    private val gone = HashMap<String, Long>()

    /** When each was read. It is not read again at once when there was no room to keep it. */
    private val readAt = HashMap<String, Long>()

    fun bitmap(id: String): Bitmap? {
        news
        return memory[id]?.bitmap
    }

    /** It could not be had, so far. */
    fun failed(id: String): Boolean {
        news
        return id in failures
    }

    private fun missing(id: String, side: Int, view: InView): Boolean {
        if (id in underway || id in resting || (failures[id] ?: 0) >= MOST_TRIES) return false
        gone[id]?.let { then -> if ((view.listed(id) ?: then) <= then) return false }
        val kept = memory[id] ?: return side > 0 && readAt[id]?.let { now() - it < NO_ROOM_MS } != true
        return kept.side * ENOUGH < side
    }

    private data class Next(val id: String, val turn: Int)

    /** Reads what comes into view, for as long as the terminal is shown and the Mac is there. */
    suspend fun follow(view: InView) = coroutineScope {
        // Perhaps the Mac was away.
        failures.clear()
        resting.clear()
        gone.clear()
        launch { snapshotFlow { view.ids }.collect(Leaving(this)::now) }
        snapshotFlow {
            val turn = news
            if (underway.size < AT_ONCE) view.first { id, side -> missing(id, side, view) }?.let { Next(it, turn) } else null
        }.filterNotNull().collect { (id) ->
            // It may be long ago that this was found.
            if (underway.size < AT_ONCE && missing(id, view.side(id), view)) {
                underway += id
                news++
                launch { fetch(this@coroutineScope, id, view) }
            }
        }
    }

    private suspend fun fetch(scope: CoroutineScope, id: String, view: InView) {
        try {
            val side = settled(id, view)
            if (side == 0) return
            val picture = when (val answer = read(id, side)) {
                is TermShot.Ready -> withContext(work) { decode(answer.picture.bytes, side)?.asAndroidBitmap()?.also { it.prepareToDraw() } }
                is TermShot.Failed -> {
                    if (answer.gone) gone[id] = view.listed(id) ?: Long.MIN_VALUE
                    null
                }
            }
            if (picture == null) return fail(scope, id)
            memory.put(id, ShotMemory.Kept(picture, side))
            gone -= id
            readAt[id] = now()
            failures -= id
        } finally {
            underway -= id
            news++
        }
    }

    /** The size it is needed in, once a finger has let it come to rest. What only flies by is not read. */
    private suspend fun settled(id: String, view: InView): Int {
        if (memory[id] == null) {
            delay(PASSING_MS)
            return view.side(id)
        }
        var side: Int
        do {
            side = view.side(id)
            delay(ZOOMING_MS)
        } while (side != view.side(id))
        return side
    }

    private fun fail(scope: CoroutineScope, id: String) {
        val times = (failures[id] ?: 0) + 1
        failures[id] = times
        resting += id
        scope.launch {
            delay(REST_MS * times * times)
            resting -= id
            news++
        }
    }

    /** Drops the pictures that are not in the terminal any more. A program that draws all of it anew brings them back at once. */
    private inner class Leaving(private val scope: CoroutineScope) {
        private var there = emptySet<String>()
        private val leaving = HashSet<String>()

        fun now(ids: Set<String>) {
            leaving -= ids
            val left = there - ids
            there = ids
            if (left.isEmpty()) return
            leaving += left
            scope.launch {
                delay(LEAVING_MS)
                left.filter { leaving.remove(it) }.forEach {
                    memory.drop(it)
                    failures -= it
                    gone -= it
                    readAt -= it
                }
            }
        }
    }

    companion object {
        /** The Mac does four things at a time that take long, for all of the app. */
        const val AT_ONCE = 2
        const val MOST_TRIES = 3

        /** A picture is stretched by this much before a larger one is asked for. */
        const val ENOUGH = 1.25f
        const val PASSING_MS = 60L
        const val ZOOMING_MS = 250L
        const val REST_MS = 2_000L
        const val LEAVING_MS = 10_000L
        const val NO_ROOM_MS = 10_000L
    }
}
