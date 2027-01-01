package dev.nyx.android.link

/**
 * The workspace as the app shows it: terminals, agents and web pages. An editor is for the Mac alone, and so is a tab that has
 * nothing else. [SwitchLink] is the one place that does this, so no screen has to think of it.
 */
fun Workspace.withoutEditors(): Workspace {
    val editors = panes().filter { it.kind == Pane.Kind.Editor }.mapTo(HashSet()) { it.id }
    if (editors.isEmpty()) return this
    return Workspace(windows.map { window -> window.copy(tabs = window.tabs.mapNotNull { it.without(editors) }) }, editors)
}

/** An editor runs in [pane] on the Mac. It was not closed, and is what it was once the editor ends. */
fun Workspace?.isEditor(pane: Long): Boolean = this != null && pane in editors

private fun Tab.without(hidden: Set<Long>): Tab? {
    if (panes.none { it.id in hidden }) return this
    return layout.without(hidden)?.let { copy(layout = it, panes = panes.filter { pane -> pane.id !in hidden }) }
}

/** Its neighbours take the room of the panes that are [gone]. Null when nothing is left. */
internal fun Layout.without(gone: Set<Long>): Layout? = when (this) {
    is Layout.Leaf -> takeIf { it.pane !in gone }
    is Layout.Split -> {
        val first = first.without(gone)
        val second = second.without(gone)
        if (first != null && second != null) copy(first = first, second = second) else first ?: second
    }
}
