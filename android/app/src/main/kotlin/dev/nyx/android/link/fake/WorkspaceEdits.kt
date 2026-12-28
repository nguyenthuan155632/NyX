package dev.nyx.android.link.fake

import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace


/** Puts [added] to the right of [pane], or below it. */
fun Workspace.split(pane: Long, right: Boolean, added: Pane): Workspace = changeTabOf(pane) { tab ->
    tab.copy(layout = tab.layout.split(pane, right, added.id), panes = tab.panes + added)
}

/** Without [pane]. Its neighbour takes the room, and a tab goes with its last pane. */
fun Workspace.without(pane: Long): Workspace = changeTabOf(pane) { tab ->
    tab.layout.without(pane)?.let { layout ->
        tab.copy(layout = layout, panes = tab.panes.filter { it.id != pane })
    }
}

fun Workspace.changePane(pane: Long, change: (Pane) -> Pane): Workspace = changeTabOf(pane) { tab ->
    tab.copy(panes = tab.panes.map { if (it.id == pane) change(it) else it })
}

/** With another tab, [id], behind the last one of the window of [pane]. It is in the same folder and has [added] alone. */
fun Workspace.withTabLike(pane: Long, added: Pane, id: Long): Workspace = copy(
    windows = windows.map { window ->
        val like = window.tabs.find { tab -> tab.panes.any { it.id == pane } } ?: return@map window
        window.copy(tabs = window.tabs + like.copy(id = id, layout = Layout.Leaf(added.id), panes = listOf(added)))
    },
)

private fun Workspace.changeTabOf(pane: Long, change: (Tab) -> Tab?): Workspace = copy(
    windows = windows.map { window ->
        window.copy(
            tabs = window.tabs.mapNotNull { tab -> if (tab.panes.any { it.id == pane }) change(tab) else tab },
        )
    },
)

private fun Layout.split(pane: Long, right: Boolean, added: Long): Layout = when (this) {
    is Layout.Leaf -> if (this.pane == pane) Layout.Split(right, 0.5f, this, Layout.Leaf(added)) else this
    is Layout.Split -> copy(first = first.split(pane, right, added), second = second.split(pane, right, added))
}

private fun Layout.without(pane: Long): Layout? = when (this) {
    is Layout.Leaf -> takeIf { it.pane != pane }
    is Layout.Split -> {
        val first = first.without(pane)
        val second = second.without(pane)
        if (first != null && second != null) copy(first = first, second = second) else first ?: second
    }
}
