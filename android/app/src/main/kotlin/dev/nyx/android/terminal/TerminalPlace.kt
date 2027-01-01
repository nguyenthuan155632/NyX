package dev.nyx.android.terminal

import dev.nyx.android.R
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.isEditor
import dev.nyx.android.words.Words

/** Where the terminal is: a pane of a tab. The [tab] is null when it is not known, or gone. */
data class TerminalPlace(
    val tab: Tab?,
    val pane: Long,
    /** It turned into an editor while it was open here. Otherwise nothing leads to one. */
    val isEditor: Boolean = false,
) {
    /** In the order they stand on the Mac, from the left and from the top. */
    val panes: List<Pane> = tab?.let { tab ->
        val order = tab.layout.panes()
        tab.panes.sortedBy { pane -> order.indexOf(pane.id).let { if (it < 0) Int.MAX_VALUE else it } }
    }.orEmpty()

    val current: Pane? get() = panes.find { it.id == pane }
    fun title(words: Words): String = tab?.title ?: words.text(R.string.agent_terminal)

    /** The pane [step] places further on, or null at the end of the row. */
    fun neighbour(step: Int): Long? {
        val here = panes.indexOfFirst { it.id == pane }
        return if (here < 0) null else panes.getOrNull(here + step)?.id
    }

    /** Where to go when this pane is closed. */
    val nextBest: Long? get() = neighbour(1) ?: neighbour(-1) ?: panes.firstOrNull { it.id != pane }?.id

    /** Who gets a selected text: this pane if it is an agent, else the first agent of the tab. */
    val agent: Pane?
        get() = current?.takeIf { it.kind == Pane.Kind.Agent } ?: panes.find { it.kind == Pane.Kind.Agent }
}

fun Workspace?.place(tab: Long, pane: Long) = TerminalPlace(
    tab = this?.windows.orEmpty().flatMap { it.tabs }.find { it.id == tab },
    pane = pane,
    isEditor = isEditor(pane),
)

private fun Layout.panes(): List<Long> = when (this) {
    is Layout.Leaf -> listOf(pane)
    is Layout.Split -> first.panes() + second.panes()
}
