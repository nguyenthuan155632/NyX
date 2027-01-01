package dev.nyx.android.agent

import dev.nyx.android.R
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * A new session is there, for whoever still is on the page of the agent in [from], or at the tabs for [NewSessions.TABS]. It
 * [isAgent] unless it is a shell, or no agent showed up in time.
 */
data class Arrival(val from: Long, val window: Long, val tab: Long, val pane: Long, val isAgent: Boolean)

/**
 * Starts agents like one that is open, or what was chosen at the tabs, each in a tab of its own, and says when there is
 * something to go to. It goes on while the phone is turned or the page is left, but then nobody is taken anywhere. To be used on
 * the main thread.
 */
class NewSessions(
    private val scope: CoroutineScope,
    private val words: Words,
    private val link: NyxLink,
    private val agents: () -> AgentLink,
    private val tabs: () -> TabsLink,
    /** Keeps what the new agent in a pane is told first, until it stands in its conversation. */
    private val first: (pane: Long, text: String) -> Unit,
    private val say: (String) -> Unit,
) {
    private val _starting = MutableStateFlow<Set<Long>>(emptySet())

    /** The panes of the agents that one like them is being started for, and [TABS] for one from there. */
    val starting: StateFlow<Set<Long>> = _starting.asStateFlow()

    private val _arrivals = Channel<Arrival>(Channel.CONFLATED)
    val arrivals: Flow<Arrival> = _arrivals.receiveAsFlow()

    /** Those whose page was not left since. */
    private val waitedFor = mutableSetOf<Long>()

    /** One like the agent in [pane]. Nothing is done while the last one for it is on its way: it would be a second tab. */
    fun start(pane: Long) = start(pane, isShell = false) { agents().startLike(pane) }

    private val _refused = MutableStateFlow<String?>(null)

    /** Why the Mac did not open what was chosen at the tabs last, as a sentence for the sheet that is open there. */
    val refused: StateFlow<String?> = _refused.asStateFlow()

    private val _unsent = MutableStateFlow<String?>(null)

    /** The first prompt of what was not opened, when its sheet was gone by then. It is for the next one. */
    val unsent: StateFlow<String?> = _unsent.asStateFlow()

    fun takeUnsent() {
        _unsent.value = null
    }

    /** Where the person is, as [isAt] was told last. */
    private var place: Long? = null

    /** The sheet for a new session that is open at the tabs. */
    private var sheet: Int? = null

    /** The sheet with this [number] is open at the tabs, or none. Each has a number of its own. */
    fun showsSheet(number: Int?) {
        sheet = number
    }

    /** The person begins anew. */
    fun forgetRefusal() {
        _refused.value = null
    }

    /** What was chosen at the tabs. */
    fun start(order: TabOrder) {
        val from = sheet
        start(TABS, order.isShell, order.prompt) {
            forgetRefusal()
            tabs().start(order).onFailure { refuse(notDone(it).text(words), order.prompt, from) }.getOrNull()
        }
    }

    /** Says [why] where the person sees it, and keeps the [prompt] unless it still stands in the sheet it came [from]. */
    private fun refuse(why: String, prompt: String?, from: Int?) {
        val open = sheet.takeIf { place == TABS }
        if (prompt != null && (open == null || open != from)) _unsent.update { listOfNotNull(it, prompt).joinToString("\n") }
        if (open != null) _refused.value = why else say(why)
    }

    private fun start(from: Long, isShell: Boolean, prompt: String? = null, open: suspend () -> Long?) {
        if (from in _starting.value) return
        _starting.update { it + from }
        waitedFor += from
        val run = link.run.value.number
        scope.launch {
            try {
                val new = open() ?: return@launch
                if (prompt != null) first(new, prompt)
                val found = withTimeoutOrNull(AGENT_MS) { link.workspace.first { now -> now.pane(new)?.let { isShell || it.kind == Pane.Kind.Agent } == true } } != null
                // After another start of NyX the number is that of some other pane.
                if (link.run.value.number == run) arrived(from, new, found, isShell, prompt != null)
            } finally {
                _starting.update { it - from }
                waitedFor -= from
            }
        }
    }

    /** The page of the agent in [place] is open now, or the tabs for [TABS], or neither for null. */
    fun isAt(place: Long?) {
        this.place = place
        waitedFor.retainAll { it == place }
    }

    private fun arrived(from: Long, new: Long, found: Boolean, isShell: Boolean, hasPrompt: Boolean) {
        val at = link.workspace.value.arrival(from, new, isAgent = found && !isShell)
        val waits = at != null && from in waitedFor
        if (at != null && waits) _arrivals.trySend(at)
        when {
            waits -> if (!found && hasPrompt) say(words.text(R.string.new_session_prompt_waits))
            isShell -> say(words.text(R.string.new_session_shell))
            found -> say(words.text(R.string.new_session_started))
            else -> say(words.text(R.string.new_session_tab_only))
        }
    }

    companion object {
        /** Not from an agent: no pane has this id. */
        const val TABS = 0L

        /** From the tab to the agent in it, whose program takes some seconds to start. */
        const val AGENT_MS = 15_000L
    }
}

private fun Workspace?.arrival(from: Long, new: Long, isAgent: Boolean): Arrival? =
    this?.windows.orEmpty().firstNotNullOfOrNull { window ->
        window.tabs.find { tab -> tab.panes.any { it.id == new } }?.let { Arrival(from, window.id, it.id, new, isAgent) }
    }
