package dev.nyx.android.link.fake

import dev.nyx.android.link.Layout
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * A Mac that is not there: sample content, believable delays, nothing stored.
 *
 * What a code leads to: [NO_ANSWER_CODE], [WRONG_CODE] and [EXPIRED_CODE] fail in their own way, every
 * other code pairs. [show] jumps to any state, for the debug menu.
 */
class FakeLink(
    private val scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : NyxLink {
    private val _state = MutableStateFlow<LinkState>(LinkState.Unpaired)
    override val state: StateFlow<LinkState> = _state.asStateFlow()

    private val _workspace = MutableStateFlow<Workspace?>(null)
    override val workspace: StateFlow<Workspace?> = _workspace.asStateFlow()

    /** The one thing under way. A new request replaces it. */
    private var job: Job? = null
    private var nextId = 1000L

    enum class Scene(val label: String) {
        EnterCode("Enter the code"),
        Searching("Looking for the Mac"),
        Paired("Paired"),
        NotAnswering("Can’t reach the Mac"),
        WrongCode("Wrong code"),
        CodeExpired("Code expired"),
        AgentWaiting("Home, an agent is waiting"),
        NothingWaiting("Home, nothing waiting"),
        Loading("Home, before the first snapshot"),
        Reconnecting("Home, reconnecting"),
    }

    fun show(scene: Scene) {
        job?.cancel()
        when (scene) {
            Scene.EnterCode -> _state.value = LinkState.Unpaired
            Scene.Searching -> _state.value = LinkState.Searching
            Scene.Paired -> _state.value = LinkState.JustPaired(MAC)
            Scene.NotAnswering -> _state.value = LinkState.Unreachable(Reason.NotAnswering)
            Scene.WrongCode -> _state.value = LinkState.Unreachable(Reason.WrongCode)
            Scene.CodeExpired -> _state.value = LinkState.Unreachable(Reason.CodeExpired)
            Scene.AgentWaiting -> connected(SampleWorkspace.waiting(now()))
            Scene.NothingWaiting -> connected(SampleWorkspace.quiet(now()))
            Scene.Loading -> connected(null)
            Scene.Reconnecting -> {
                _workspace.update { it ?: SampleWorkspace.quiet(now()) }
                _state.value = LinkState.Reconnecting(MAC)
            }
        }
    }

    override fun pair(code: String) = search(code)

    override fun pairScanned(payload: String) = search(code = null)

    override fun pairAt(address: String, code: String) = search(code)

    override fun cancel() = unpair()

    override fun retry() {
        when (_state.value) {
            is LinkState.Unreachable -> search(code = null)
            is LinkState.Reconnecting -> launchOnly {
                delay(RECONNECT_MS)
                _state.value = LinkState.Connected(MAC)
            }
            else -> Unit
        }
    }

    override fun acknowledgePaired() {
        if (_state.value !is LinkState.JustPaired) return
        connected(null)
        launchOnly {
            delay(SNAPSHOT_MS)
            _workspace.value = SampleWorkspace.waiting(now())
        }
    }

    override fun unpair() {
        job?.cancel()
        _workspace.value = null
        _state.value = LinkState.Unpaired
    }

    override fun newTab(window: Long) {
        scope.launch {
            delay(CHANGE_MS)
            val pane = Pane(nextId++, "shell", Pane.Kind.Shell, Pane.State.Idle)
            val tab = Tab(nextId++, "New tab", "~", null, Layout.Leaf(pane.id), listOf(pane))
            _workspace.update { old ->
                old?.copy(windows = old.windows.map { if (it.id == window) it.copy(tabs = it.tabs + tab) else it })
            }
        }
    }

    override fun answer(pane: Long, text: String) {
        scope.launch {
            delay(CHANGE_MS)
            changePane(pane) { it.copy(state = Pane.State.Working, since = now(), question = null) }
        }
    }

    private fun search(code: String?) {
        _state.value = LinkState.Searching
        launchOnly {
            delay(SEARCH_MS)
            _state.value = when (code) {
                NO_ANSWER_CODE -> LinkState.Unreachable(Reason.NotAnswering)
                WRONG_CODE -> LinkState.Unreachable(Reason.WrongCode)
                EXPIRED_CODE -> LinkState.Unreachable(Reason.CodeExpired)
                else -> LinkState.JustPaired(MAC)
            }
        }
    }

    private fun connected(workspace: Workspace?) {
        _workspace.value = workspace
        _state.value = LinkState.Connected(MAC)
    }

    private fun changePane(id: Long, change: (Pane) -> Pane) = _workspace.update { old ->
        old?.copy(
            windows = old.windows.map { window ->
                window.copy(
                    tabs = window.tabs.map { tab ->
                        tab.copy(panes = tab.panes.map { if (it.id == id) change(it) else it })
                    },
                )
            },
        )
    }

    private fun launchOnly(block: suspend () -> Unit) {
        job?.cancel()
        job = scope.launch { block() }
    }

    companion object {
        const val NO_ANSWER_CODE = "000000"
        const val WRONG_CODE = "000001"
        const val EXPIRED_CODE = "000002"

        const val SEARCH_MS = 2_600L
        const val RECONNECT_MS = 1_500L
        const val SNAPSHOT_MS = 700L
        const val CHANGE_MS = 400L

        private const val MAC = SampleWorkspace.MAC_NAME
    }
}
