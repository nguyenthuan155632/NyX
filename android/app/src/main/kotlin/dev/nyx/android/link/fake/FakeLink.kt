package dev.nyx.android.link.fake

import dev.nyx.android.link.Feature
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Limits
import dev.nyx.android.link.LinkReading
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.MacInfo
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Run
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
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
 * What a code leads to: [NO_ANSWER_CODE], [WRONG_CODE], [EXPIRED_CODE] and [NO_NETWORK_CODE] fail in their own
 * way, every other code pairs. [show] jumps to any state, for the debug menu.
 */
class FakeLink(
    private val scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : NyxLink {
    private val _state = MutableStateFlow<LinkState>(LinkState.Unpaired)
    override val state: StateFlow<LinkState> = _state.asStateFlow()

    private val _workspace = MutableStateFlow<Workspace?>(null)
    override val workspace: StateFlow<Workspace?> = _workspace.asStateFlow()

    /** It follows the state for as long as [scope] lives, so only once somebody asks. */
    override val limits: StateFlow<Limits> = MutableStateFlow(Limits(file = 32 * 1024 * 1024))
    override val features = MutableStateFlow<Set<Feature>?>(Feature.entries.toSet())

    override val run = MutableStateFlow(Run())

    override val mac: StateFlow<MacInfo?> by lazy { FakeMacInfo(state, scope, now).mac }

    /** The one thing under way. A new request replaces it. */
    private var job: Job? = null
    private var nextId = 1000L
    private var triesLeft = TRIES

    enum class Scene(val label: String) {
        EnterCode("Enter the code"),
        NoMac("No Mac paired, after unpairing"),
        Searching("Connecting to the Mac"),
        Checking("Checking the code"),
        Paired("Paired"),
        NotAnswering("Can’t reach the Mac"),
        WrongCode("Wrong code"),
        CodeExpired("Code expired"),
        TooManyTries("Too many wrong codes"),
        NoNetwork("The phone has no network"),
        TailscaleOff("Tailscale is off"),
        OtherVersion("Pairing, versions don’t match"),
        AgentWaiting("Home, an agent is waiting"),
        NothingWaiting("Home, nothing waiting"),
        DialogOpen("Home, a dialog is open in a terminal"),
        AgentKept("Home, an agent is kept on the Mac"),
        NoTabs("Home, no tabs open"),
        Loading("Home, before the first snapshot"),
        VersionMismatch("Home, versions don’t match"),
        Reconnecting("Home, Mac offline"),
        ReconnectingTailscaleOff("Home, Tailscale is off"),
        NotKnown("Home, the Mac doesn’t know this phone"),
    }

    fun show(scene: Scene) {
        job?.cancel()
        when (scene) {
            Scene.EnterCode -> _state.value = LinkState.Unpaired
            Scene.NoMac -> {
                if (_state.value !is LinkState.Connected) connected(SampleWorkspace.quiet(now()))
                launchOnly {
                    delay(CHANGE_MS)
                    unpair()
                }
            }
            Scene.Searching -> _state.value = LinkState.Searching(ADDRESS)
            Scene.Checking -> _state.value = LinkState.Checking
            Scene.Paired -> _state.value = LinkState.JustPaired(MAC)
            Scene.NotAnswering -> _state.value = LinkState.Unreachable(Reason.NotAnswering)
            Scene.WrongCode -> _state.value = LinkState.Unreachable(Reason.WrongCode, TRIES)
            Scene.CodeExpired -> _state.value = LinkState.Unreachable(Reason.CodeExpired)
            Scene.TooManyTries -> _state.value = LinkState.Unreachable(Reason.TooManyTries)
            Scene.NoNetwork -> _state.value = LinkState.Unreachable(Reason.NoNetwork)
            Scene.TailscaleOff -> _state.value = LinkState.Unreachable(Reason.TailscaleOff)
            Scene.OtherVersion -> _state.value = LinkState.Unreachable(Reason.OtherVersion)
            Scene.AgentWaiting -> connected(SampleWorkspace.waiting(now()))
            Scene.NothingWaiting -> connected(SampleWorkspace.quiet(now()))
            Scene.DialogOpen -> connected(SampleWorkspace.dialog(now()))
            Scene.AgentKept -> connected(SampleWorkspace.kept(now()))
            Scene.NoTabs -> connected(Workspace(emptyList()))
            Scene.Loading -> connected(null)
            Scene.VersionMismatch -> {
                _workspace.value = null
                _state.value = LinkState.VersionMismatch(MAC, macVersion = "2.2", neededVersion = "2.4")
            }
            Scene.Reconnecting -> {
                _workspace.update { it ?: SampleWorkspace.quiet(now()) }
                _state.value = LinkState.Reconnecting(MAC, lastSeen = now())
            }
            Scene.ReconnectingTailscaleOff -> {
                _workspace.update { it ?: SampleWorkspace.quiet(now()) }
                _state.value = LinkState.Reconnecting(MAC, lastSeen = now(), tailscaleOff = true)
            }
            Scene.NotKnown -> {
                _workspace.value = null
                _state.value = LinkState.NotKnown(MAC)
            }
        }
    }

    override fun pair(code: String) = search(code)

    override suspend fun readLink(payload: String): LinkReading =
        if (payload.startsWith("nyx://pair?")) LinkReading.Offer(MAC, ADDRESS) else LinkReading.NoLink

    override fun pairScanned(payload: String) = search(code = null)

    override fun pairAt(address: String, code: String): Boolean {
        search(code, address)
        return true
    }

    override fun pairAgain() {
        if (_state.value is LinkState.NotKnown) _state.value = LinkState.PairAgain(MAC)
    }

    override fun cancel() {
        if (_state.value is LinkState.PairAgain) _state.value = LinkState.NotKnown(MAC) else unpair()
    }

    override fun retry() {
        when (_state.value) {
            is LinkState.Unreachable -> search(code = null)
            is LinkState.Reconnecting -> launchOnly {
                delay(RECONNECT_MS)
                _state.value = LinkState.Connected(MAC)
            }
            is LinkState.VersionMismatch, is LinkState.NotKnown -> launchOnly {
                delay(RECONNECT_MS)
                connected(SampleWorkspace.quiet(now()))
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
                if (window == NyxLink.NEW_WINDOW) {
                    old?.copy(windows = old.windows + Window(nextId++, old.windows.size + 1, listOf(tab)))
                } else {
                    old?.copy(windows = old.windows.map { if (it.id == window) it.copy(tabs = it.tabs + tab) else it })
                }
            }
        }
    }

    /** Why the next answers are not taken, which is told after [CHANGE_MS]. */
    var answerRefusal: String? = null

    override suspend fun answer(pane: Long, text: String): Result<Unit> {
        answerRefusal?.let {
            delay(CHANGE_MS)
            return Result.failure(Exception(it))
        }
        scope.launch {
            delay(CHANGE_MS)
            changePane(pane) { it.copy(state = Pane.State.Working, since = now(), question = null, hasDialog = false) }
        }
        return Result.success(Unit)
    }

    /** What was done on the Mac by something else than this link. */
    fun change(edit: (Workspace) -> Workspace) = _workspace.update { it?.let(edit) }

    private fun search(code: String?, address: String = ADDRESS) {
        _state.value = LinkState.Searching(address)
        launchOnly {
            delay(SEARCH_MS - CHECK_MS)
            val found = code != NO_ANSWER_CODE && code != NO_NETWORK_CODE
            if (found) _state.value = LinkState.Checking
            delay(CHECK_MS)
            _state.value = when (code) {
                NO_ANSWER_CODE -> LinkState.Unreachable(Reason.NotAnswering)
                NO_NETWORK_CODE -> LinkState.Unreachable(Reason.NoNetwork)
                WRONG_CODE -> LinkState.Unreachable(Reason.WrongCode, triesLeft).also {
                    triesLeft = (triesLeft - 1).coerceAtLeast(0)
                }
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
        const val NO_NETWORK_CODE = "000003"

        const val ADDRESS = "macbook-pro.tailnet.ts.net"
        private const val TRIES = 3

        /** From the code to what comes of it. The last part of it is [CHECK_MS]. */
        const val SEARCH_MS = 2_600L
        const val CHECK_MS = 900L
        const val RECONNECT_MS = 1_500L
        const val SNAPSHOT_MS = 700L
        const val CHANGE_MS = 400L

        private const val MAC = SampleWorkspace.MAC_NAME
    }
}
