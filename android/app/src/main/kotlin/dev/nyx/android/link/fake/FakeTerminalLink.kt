package dev.nyx.android.link.fake

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import kotlinx.coroutines.CoroutineScope

/**
 * The insides of the panes of the [FakeLink]: the test run and the server log of the designs, and a shell that
 * echoes what is typed. A pane keeps its content while it is not looked at.
 */
class FakeTerminalLink(
    private val scope: CoroutineScope,
    private val link: NyxLink,
    /** Changes the workspace of the stand-in Mac when a pane is opened or closed here. */
    private val edit: ((Workspace) -> Workspace) -> Unit,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : TerminalLink {
    private val panes = mutableMapOf<Long, FakeSession>()
    private var nextPane = 5000L

    override fun open(pane: Long): TerminalSession = panes.getOrPut(pane) {
        FakeSession(pane, scope, link, FakeShell(link.workspace.value?.pane(pane)), now, edit) { nextPane++ }
    }.also { it.look() }

    internal fun paste(pane: Long, text: String) {
        panes[pane]?.paste(text)
    }
}

internal val LinkState.isUp: Boolean get() = this is LinkState.Connected

/** What stands for all that [runs]. */
internal fun listedOf(runs: List<String>): String = Integer.toHexString(runs.hashCode())

/** Whether what [runs] may be closed: not when the person was told of something else. */
internal fun allows(force: Boolean, listed: String?, runs: List<String>): Boolean = force && (listed == null || listed == listedOf(runs))

/** What a pane runs that closing would stop, or null. */
internal fun Pane.runningCommand(): String? = when (state) {
    Pane.State.Running, Pane.State.Working, Pane.State.Waiting -> detail ?: name
    else -> null
}
