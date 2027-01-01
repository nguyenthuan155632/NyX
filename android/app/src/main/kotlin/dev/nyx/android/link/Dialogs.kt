package dev.nyx.android.link

/**
 * Marks the agents that wait without an [ask][Pane.ask]: a dialog is open in their terminal, such as the question whether to
 * trust a folder, and no answer of a phone reaches it. Only for a Mac that says what can be answered, as one with
 * [Feature.Agents] does: with any other the words of a question are all there is, and a line of text answers it.
 */
fun Workspace.withDialogs(): Workspace {
    if (panes().none { it.waitsInTerminal }) return this
    return copy(
        windows = windows.map { window ->
            window.copy(tabs = window.tabs.map { tab -> tab.copy(panes = tab.panes.map { if (it.waitsInTerminal) it.copy(hasDialog = true) else it }) })
        },
    )
}

private val Pane.waitsInTerminal: Boolean
    get() = kind == Pane.Kind.Agent && state == Pane.State.Waiting && ask == null && !isKept

/**
 * What the Mac says of the dialog, where that is a sentence. Mostly it is only what the agent calls its state, "dialog open" or
 * "permission prompt", which says less than the app does.
 */
val Pane.dialogSays: String?
    get() = question?.trim()?.takeIf { hasDialog && it.isNotEmpty() && (!it.first().isLowerCase() || it.endsWith("?")) }
