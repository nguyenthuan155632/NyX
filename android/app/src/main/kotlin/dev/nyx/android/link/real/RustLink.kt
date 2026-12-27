package dev.nyx.android.link.real

import android.util.Log
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Workspace
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.security.GeneralSecurityException

/** How this phone introduces itself. */
internal data class Phone(val name: String, val appVersion: String)

/**
 * The NyX on a real Mac. Pairs with it once, and from then on keeps a session open for as long as the app
 * runs.
 *
 * [scope] has to run one thing at a time: everything here is only touched from there. At most one job is
 * under way, a search for a Mac or the [Keeper] of the session.
 */
internal class RustLink(
    private val core: Core,
    private val store: PairingStore,
    private val discovery: Discovery,
    wakes: Flow<Unit>,
    private val phone: Phone,
    private val scope: CoroutineScope,
) : NyxLink {
    private var phase: Phase = store.mac()?.let { Phase.Paired(it, seen = true, online = false) } ?: Phase.Unpaired
        set(value) {
            field = value
            _state.value = value.shown
        }
    private val _state = MutableStateFlow(phase.shown)
    override val state: StateFlow<LinkState> = _state.asStateFlow()

    private val _workspace = MutableStateFlow<Workspace?>(null)
    override val workspace: StateFlow<Workspace?> = _workspace.asStateFlow()

    private val _problems = MutableSharedFlow<String>(extraBufferCapacity = 8)
    override val problems: Flow<String> = _problems.asSharedFlow()

    private var job: Job? = null
    private var keeper: Keeper? = null
    private var lastSearch: Search? = null
    private var saved: Pairing? = null

    /** Where to look for a Mac, and the code to pair with. */
    private class Search(val code: String, val candidates: Flow<Candidate>)

    init {
        scope.launch {
            if (phase !is Phase.Paired) return@launch
            val pairing = store.load()
            saved = pairing
            if (pairing != null) keep(pairing) else forgotten("The pairing on this phone can’t be read. Pair it again.")
        }
        scope.launch { wakes.collect { keeper?.wake() } }
    }

    override fun pair(code: String) = search(Search(code, nearby()))

    override fun pairScanned(payload: String) {
        scope.launch {
            when (val link = core.parsePairingLink(payload)) {
                is Answer.Ok -> start(Search(link.value.code, flowOf(Candidate(link.value.addrs))))
                is Answer.Failed -> _problems.emit("That isn’t a pairing code from NyX. Go back and scan the one your Mac shows.")
            }
        }
    }

    override fun pairAt(address: String, code: String) {
        val addr = parseAddress(address)
        if (addr != null) {
            search(Search(code, flowOf(Candidate(listOf(addr)))))
        } else {
            scope.launch { _problems.emit("“$address” isn’t a name or an IP address.") }
        }
    }

    override fun cancel() {
        scope.launch {
            if (phase is Phase.Paired) return@launch
            job?.cancel()
            move(Move.Cancel)
        }
    }

    override fun retry() {
        scope.launch {
            when (phase) {
                is Phase.Failed -> lastSearch?.let(::start)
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
            val pairing = keeper?.pairing
            forgotten(problem = null)
            if (pairing != null) sayGoodbye(pairing)
        }
    }

    override fun newTab(window: Long) = ask("open a tab", Request.NewTab(window))

    override fun answer(pane: Long, text: String) = ask("send the answer", Request.Answer(pane, text))

    private fun ask(what: String, request: Request) {
        scope.launch {
            val answer = keeper?.request(request) ?: Answer.Failed(CoreError(CoreError.CLOSED))
            if (answer is Answer.Failed) _problems.emit(couldNot(what, answer.error))
        }
    }

    private fun move(move: Move) {
        phase = phase.after(move)
    }

    private fun search(search: Search) {
        scope.launch { start(search) }
    }

    private fun start(search: Search) {
        if (phase is Phase.Paired) return
        lastSearch = search
        job?.cancel()
        move(Move.Search)
        job = scope.launch {
            val error = searchMac(search.candidates, FIND_MS, GRACE_MS) { attempt(it, search.code) } ?: return@launch
            move(Move.Fail(reason(error)))
            beside(error)?.let { _problems.emit(it) }
        }
    }

    /** The Macs on the network, and after a moment the one this phone knew before, wherever that was. */
    private fun nearby(): Flow<Candidate> = merge(
        discovery.macs().map { Candidate(it) },
        flow {
            val known = store.lastAddresses()
            if (known.isEmpty()) return@flow
            delay(GUESS_AFTER_MS)
            emit(Candidate(known, guess = true))
        },
    )

    /** Tries the code at [addrs]. Null when the phone is paired, which is stored by then. */
    private suspend fun attempt(addrs: List<String>, code: String): CoreError? {
        // The Mac may pair the phone although nobody waits for it here any more, so this is not left early.
        val answer = withContext(NonCancellable) { core.pair(addrs, code, phone.name, addrs.size * PAIR_MS) }
        val stopped = !currentCoroutineContext().isActive
        return when (answer) {
            is Answer.Failed -> answer.error
            is Answer.Ok -> {
                val pairing = Pairing.of(answer.value, addrs)
                if (stopped) {
                    scope.launch { sayGoodbye(pairing) }
                    throw CancellationException("the search was stopped")
                }
                save(pairing)
                move(Move.Pair(pairing.mac))
                keep(pairing)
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
            _problems.tryEmit("This phone couldn’t store the pairing, so it lasts until the app is closed.")
        }
    }

    private fun keep(pairing: Pairing) {
        val keeper = Keeper(core, discovery, phone, pairing)
        this.keeper = keeper
        // A search that led here is about to end by itself.
        job = scope.launch {
            keeper.run(
                onUp = {
                    save(it)
                    move(Move.Up(it.mac))
                },
                onWorkspace = { _workspace.value = it },
                onDown = { move(Move.Down) },
            )
            // It only ends when the Mac does not know this phone.
            forgotten("${keeper.pairing.mac} doesn’t know this phone any more. Pair it again.")
        }
    }

    private fun forgotten(problem: String?) {
        store.forget()
        saved = null
        keeper = null
        job?.cancel()
        job = null
        _workspace.value = null
        move(Move.Forget)
        problem?.let(_problems::tryEmit)
    }

    /** Has the Mac forget this phone, on a connection of its own: the session is gone already. */
    private suspend fun sayGoodbye(pairing: Pairing) {
        for (addr in pairing.addresses) {
            val session = core.connect(addr, pairing.credentials, phone.appVersion, CONNECT_MS)
            if (session is Answer.Failed && session.error.kind == CoreError.UNPAIRED) return
            if (session !is Answer.Ok) continue
            val answer = core.request(session.value.handle, Request.Forget, REQUEST_MS)
            core.close(session.value.handle)
            if (answer is Answer.Ok) return
        }
        _problems.emit("Couldn’t reach ${pairing.mac}, so it still lists this phone. Remove it there.")
    }

    private companion object {
        /** How long Macs are looked for. */
        const val FIND_MS = 6_000L

        /** How long another Mac may take to be found after one turned the code down. */
        const val GRACE_MS = 1_500L
        const val GUESS_AFTER_MS = 2_000L

        /** For each address. */
        const val PAIR_MS = 5_000L
    }
}

internal const val CONNECT_MS = 5_000L
internal const val REQUEST_MS = 10_000L
