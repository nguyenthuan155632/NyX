package dev.nyx.android.link.real

import android.os.SystemClock
import android.util.Log
import dev.nyx.android.R
import dev.nyx.android.link.Feature
import dev.nyx.android.link.Limits
import dev.nyx.android.link.LinkReading
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.MacInfo
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Once
import dev.nyx.android.link.Run
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.withDialogs
import dev.nyx.android.link.sameRun
import dev.nyx.android.words.Words
import java.security.GeneralSecurityException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** How this phone introduces itself. */
internal data class Phone(val name: String, val appVersion: String)

/**
 * The NyX on a real Mac. Pairs with it once, and from then on keeps a session open for as long as the app
 * runs.
 *
 * A pairing is only given up when the user unpairs, or when another one took its place. What a Mac says before a
 * session is open is not proven to come from it, so its word alone never is enough.
 *
 * [scope] has to run one thing at a time: everything here is only touched from there. At most one job is
 * under way, an attempt to pair or the [Keeper] of the session. [now] is in Unix seconds.
 */
internal class RustLink(
    private val core: Core,
    private val store: PairingStore,
    private val network: PhoneNetwork,
    wakes: Flow<Unit>,
    private val phone: Phone,
    private val words: Words,
    private val rules: DialRules,
    private val scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
    /** Whether somebody looks at the app. */
    inFront: Flow<Boolean> = flowOf(false),
    /** In milliseconds, from anywhere. */
    private val clock: () -> Long = SystemClock::uptimeMillis,
) : NyxLink {
    private var phase: Phase = store.mac()?.let { Phase.Paired(it, seen = true) } ?: Phase.Unpaired
        set(value) {
            field = value
            _state.value = value.shown
        }
    private val _state = MutableStateFlow(phase.shown)
    override val state: StateFlow<LinkState> = _state.asStateFlow()

    private val _workspace = MutableStateFlow<Workspace?>(null)
    override val workspace: StateFlow<Workspace?> = _workspace.asStateFlow()

    private val _mac = MutableStateFlow<MacInfo?>(null)
    override val mac: StateFlow<MacInfo?> = _mac.asStateFlow()

    /** They wait for a screen to show them. */
    private val _problems = Channel<String>(capacity = 8, BufferOverflow.DROP_OLDEST)
    override val problems: Flow<String> = _problems.receiveAsFlow()

    override val lastAddress: String?
        get() = rules.among(store.lastAddresses()).firstOrNull()?.let(::shortAddress)

    private val _features = MutableStateFlow<Set<Feature>?>(null)
    override val features: StateFlow<Set<Feature>?> = _features.asStateFlow()
    private val _limits = MutableStateFlow(Limits())
    override val limits: StateFlow<Limits> = _limits.asStateFlow()

    /** The session, for what is in the panes. */
    val wire = Wire(core, scope, workspace, now, words, ::tell)
    private val once = Once(scope)

    private var job: Job? = null
    private var keeper: Keeper? = null
    private var lastAttempt: Attempt? = null

    private val _run = MutableStateFlow(Run(sure = false))
    override val run: StateFlow<Run> = _run.asStateFlow()

    /** The pairing that counts, also while another one is being tried. */
    private var saved: Pairing? = null

    /** When the Mac was last known to be there. */
    private var lastSeen: Long? = null

    /** When the wait for what it says began. */
    private var waitsSince = 0L

    /** Where the Mac should be, the likeliest first, and the code to pair with. */
    private class Attempt(val addrs: List<String>, val code: String)

    init {
        scope.launch {
            if (phase !is Phase.Paired) return@launch
            val pairing = store.load()
            if (pairing != null) {
                keep(pairing)
            } else {
                // It stays where it is: the system may be able to read it another time.
                move(Move.Forget)
                tell(words.text(R.string.link_pairing_unreadable))
            }
        }
        scope.launch { wakes.collect { keeper?.wake() } }
        scope.launch { inFront.collectLatest { if (it) lookAfter() } }
    }

    /** What somebody looks at should not be old without a word. */
    private suspend fun lookAfter() {
        while (true) {
            delay(Keeper.CHECK_MS)
            if (wire.uploading) continue
            move(if (keeper?.answers { move(Move.Silent) } == false) Move.Silent else Move.Answers)
        }
    }

    /** A code alone does not say where the Mac is. This tries where it was the last time. */
    override fun pair(code: String) {
        val address = lastAddress ?: return tell(words.text(R.string.link_type_name))
        pairAt(address, code)
    }

    override suspend fun readLink(payload: String): LinkReading = when (val link = core.parsePairingLink(payload)) {
        is Answer.Failed -> LinkReading.NoLink
        is Answer.Ok -> when (val addr = rules.among(link.value.addrs).firstOrNull()) {
            null -> LinkReading.NotTailscale
            else -> LinkReading.Offer(link.value.macName, shortAddress(addr))
        }
    }

    override fun pairScanned(payload: String) {
        scope.launch {
            val link = core.parsePairingLink(payload)
            if (link !is Answer.Ok) return@launch tell(words.text(R.string.link_no_link))
            val addrs = rules.among(link.value.addrs)
            if (addrs.isEmpty()) tell(words.text(R.string.link_not_tailscale)) else start(Attempt(addrs, link.value.code))
        }
    }

    override fun pairAt(address: String, code: String): Boolean {
        val dial = rules.read(address)
        when (dial) {
            is Dial.At -> scope.launch { start(Attempt(listOf(dial.addr), code)) }
            Dial.Elsewhere -> tell(words.text(R.string.link_not_tailscale))
            Dial.NoAddress -> tell(words.text(R.string.link_no_address, address))
        }
        return dial is Dial.At
    }

    override fun pairAgain() {
        scope.launch {
            val old = saved ?: return@launch
            rest()
            move(Move.Again(old.mac))
        }
    }

    override fun cancel() {
        scope.launch {
            val old = saved
            when {
                phase is Phase.Paired -> Unit
                phase is Phase.Again && old != null -> {
                    move(Move.Resume(old.mac))
                    keep(old)
                }
                else -> {
                    job?.cancel()
                    move(Move.Cancel(old?.mac))
                }
            }
        }
    }

    override fun retry() {
        scope.launch {
            when (phase) {
                is Phase.Failed -> lastAttempt?.let(::start)
                is Phase.Paired -> keeper?.wake()
                else -> Unit
            }
        }
    }

    override fun acknowledgePaired() {
        scope.launch { move(Move.Acknowledge) }
    }

    override fun unpair() {
        scope.launch {
            val pairing = keeper?.pairing ?: saved
            rest()
            store.forget()
            saved = null
            lastSeen = null
            another()
            _mac.value = null
            move(Move.Forget)
            if (pairing != null) sayGoodbye(pairing)
        }
    }

    override fun newTab(window: Long) {
        if (window == NyxLink.NEW_WINDOW) {
            tell(words.text(R.string.link_no_window))
        } else {
            scope.launch { once.run("tab $window") { asked(words.text(R.string.do_open_a_tab), Request.NewTab(window)) } }
        }
    }

    override suspend fun answer(pane: Long, text: String): Result<Unit> = wire.act(words.text(R.string.do_send_the_answer), Request.Answer(pane, text))

    private suspend fun asked(what: String, request: Request) {
        val answer = keeper?.request(request) ?: return tell(words.couldNot(what, CoreError(CoreError.CLOSED)))
        if (answer !is Answer.Failed) return
        val why = words.couldNot(what, answer.error)
        tell(if (answer.error.leavesOpen) words.mayBeDone(why) else why)
    }

    private fun tell(problem: String) {
        _problems.trySend(problem)
    }

    private fun move(move: Move) {
        phase = phase.after(move)
    }

    /** What is known of a Mac is not true of the next. */
    private fun another() {
        _workspace.value = null
        _features.value = null
        _limits.value = Limits()
        _run.update { Run(it.number + 1, sure = false) }
        wire.forget()
    }

    /** Ends what is under way. */
    private fun rest() {
        wire.down()
        _run.update { it.copy(sure = false) }
        keeper = null
        job?.cancel()
        job = null
    }

    private fun start(attempt: Attempt) {
        rest()
        lastAttempt = attempt
        move(Move.Search(shortAddress(attempt.addrs.first())))
        job = scope.launch {
            val error = attempt(attempt) ?: return@launch
            move(Move.Fail(why(error, attempt.addrs)))
            words.beside(error)?.let(::tell)
        }
    }

    /** When nobody answers, that may be for want of a network on this side. */
    private fun why(error: CoreError, addrs: List<String>): Reason = when {
        error.kind != CoreError.NOT_ANSWERING || addrs.any(::isLocalAddr) -> reason(error)
        !network.online() -> Reason.NoNetwork
        !network.tailscale() -> Reason.TailscaleOff
        else -> Reason.NotAnswering
    }

    /** Null when the phone is paired, which is stored by then. */
    private suspend fun attempt(attempt: Attempt): CoreError? {
        // The Mac may pair the phone although nobody waits for it here any more, so this is not left early.
        val answer = withContext(NonCancellable) {
            core.pair(attempt.addrs, attempt.code, phone.name, attempt.addrs.size * PAIR_MS)
        }
        val stopped = !currentCoroutineContext().isActive
        return when (answer) {
            is Answer.Failed -> answer.error
            is Answer.Ok -> {
                val pairing = Pairing.of(answer.value, attempt.addrs, now())
                if (stopped) {
                    scope.launch { sayGoodbye(pairing) }
                    throw CancellationException("the attempt was stopped")
                }
                val old = saved
                another()
                lastSeen = null
                save(pairing)
                move(Move.Pair(pairing.mac))
                keep(pairing)
                if (old != null) scope.launch { sayGoodbye(old) }
                null
            }
        }
    }

    private fun save(pairing: Pairing) {
        if (pairing == saved) return
        saved = pairing
        try {
            store.save(pairing)
        } catch (e: GeneralSecurityException) {
            Log.w("NyxLink", "The pairing was not stored", e)
            tell(words.text(R.string.link_not_stored))
        }
    }

    private fun keep(pairing: Pairing) {
        saved = pairing
        describe()
        val keeper = Keeper(core, rules, phone, pairing, Listener(), scope, clock)
        this.keeper = keeper
        // An attempt that led here is about to end by itself.
        job = scope.launch { keeper.run() }
    }

    private inner class Listener : Keeper.Listener {
        override fun up(pairing: Pairing, session: Session) {
            save(pairing)
            seen()
            _features.value = Feature.entries.filter { it.id in session.features }.toSet()
            _limits.value = (session.limits ?: Limits()).let { if (Feature.UploadFiles.id in session.features) it else it.copy(file = null) }
            _run.update { was ->
                when (val word = session.run) {
                    // It was another NyX that had one.
                    null -> if (was.word == null) was else Run(was.number + 1)
                    // NyX was changed for a newer one since.
                    else -> if (was.word == null && _workspace.value != null) Run(was.number + 1, word = word) else was.of(word)
                }
            }
            move(Move.Up(pairing.mac))
            describe()
            wire.up(session)
        }

        override fun event(event: Event) {
            seen()
            move(Move.Answers)
            if (event is Event.Changed) changed(told(event.workspace))
            wire.take(event)
        }

        private fun told(workspace: Workspace): Workspace =
            workspace.withPlainNames().let { if (Feature.Agents in _features.value.orEmpty()) it.withDialogs() else it }

        private fun changed(now: Workspace) {
            val before = _workspace.value
            _run.update {
                val same = it.sure || before == null || sameRun(before, now)
                it.copy(number = if (same) it.number else it.number + 1, sure = true)
            }
            _workspace.value = now
        }

        override fun quiet() {
            val now = now()
            // Longer than that, and the phone slept meanwhile: the session may have ended long ago.
            val awake = now - waitsSince < Keeper.EVENT_MS / 1000 + Keeper.SILENCE_S
            waitsSince = now
            if (awake) lastSeen = maxOf(lastSeen ?: 0, now - Keeper.SILENCE_S)
        }

        private fun seen() {
            waitsSince = now()
            lastSeen = waitsSince
        }

        override fun down() {
            wire.down()
            _run.update { it.copy(sure = false) }
            val off = saved?.addresses.orEmpty().none(::isLocalAddr) && network.online() && !network.tailscale()
            move(Move.Down(lastSeen, tailscaleOff = off))
            describe()
        }

        override fun otherVersion() {
            move(Move.OtherVersion)
            describe()
        }

        override fun unknown() {
            move(Move.Unknown)
            describe()
        }
    }

    private fun describe() {
        val pairing = saved ?: return
        val hosts = pairing.addresses.map(::hostOf)
        val up = (phase as? Phase.Paired)?.way.let { it == Way.Up || it == Way.Silent }
        _mac.value = MacInfo(
            host = hosts.find { !isTailscaleV4(it) && ':' !in it },
            address = hosts.find { isTailscaleV4(it) || ':' in it },
            route = if (pairing.addresses.firstOrNull()?.let(::isLocalAddr) == true) {
                MacInfo.Route.LocalNetwork
            } else {
                MacInfo.Route.Tailscale
            },
            pairedAt = pairing.pairedAt,
            lastSeen = if (up) null else lastSeen,
        )
    }

    /** Has the Mac forget this phone, on a connection of its own: the session is gone already. */
    private suspend fun sayGoodbye(pairing: Pairing) {
        for (addr in rules.among(pairing.addresses)) {
            val session = core.connect(addr, pairing.credentials, phone.appVersion, CONNECT_MS)
            if (session is Answer.Failed && session.error.kind == CoreError.UNPAIRED) return
            if (session !is Answer.Ok) continue
            val answer = core.request(session.value.handle, Request.Forget, REQUEST_MS)
            core.close(session.value.handle)
            if (answer is Answer.Ok) return
        }
        tell(words.text(R.string.link_still_listed, pairing.mac))
    }

    private companion object {
        /** For each address. */
        const val PAIR_MS = 5_000L
    }
}

/** For a Mac that is near. */
internal const val CONNECT_MS = 5_000L

/**
 * For the farthest one. Opening takes four round trips, and the Mac waits 10 seconds for the two of them that it sees: none
 * that takes longer than 5 seconds can work.
 */
internal const val LONG_CONNECT_MS = 20_000L
internal const val REQUEST_MS = 10_000L
