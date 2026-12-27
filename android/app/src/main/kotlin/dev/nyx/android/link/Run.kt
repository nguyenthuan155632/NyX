package dev.nyx.android.link

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first

/**
 * One run of NyX on the Mac. A pane has its number for as long as that: when NyX is started again it counts from 1
 * once more, and what was meant for one agent would reach another. After a lost connection it is not [sure] that it
 * is still the same run, until the Mac has said what there is.
 *
 * [word] is what the Mac itself calls the run. One from before there was such a word leaves it out, and then the number is
 * a good guess.
 */
data class Run(val number: Int = 0, val sure: Boolean = true, val word: String? = null) {
    /** The Mac is there and calls its run [now]. */
    fun of(now: String): Run = Run(if (word == null || word == now) number else number + 1, sure = true, now)
}

/** For a Mac that never ends. */
val OnlyRun: StateFlow<Run> = MutableStateFlow(Run())

/** Waits until it is known which run this is, and says whether it is still [meant]. */
suspend fun StateFlow<Run>.isStill(meant: Int): Boolean = first { it.sure }.number == meant

/**
 * Whether [later] can only be of the same run as [before]: a pane is still in the state it was in, since the very same
 * second. When every one of them has changed that is not known, and the answer is no.
 */
fun sameRun(before: Workspace, later: Workspace): Boolean {
    val panes = later.windows.flatMap { it.tabs }.flatMap { it.panes }.associateBy { it.id }
    return before.windows.flatMap { it.tabs }.flatMap { it.panes }.any { was ->
        val now = panes[was.id]
        was.since != null && now?.since == was.since && now.state == was.state && now.kind == was.kind
    }
}
