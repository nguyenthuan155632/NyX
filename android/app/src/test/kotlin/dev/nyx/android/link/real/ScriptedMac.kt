package dev.nyx.android.link.real

import dev.nyx.android.link.Workspace
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withTimeoutOrNull

/** A Mac behind the calls of the library: what it knows, and everything that was asked of it. */
internal class ScriptedMac : Core {
    /** Where it answers. */
    var addrs = setOf(LAN)
    var code: String? = "K7MPQ2"
    var name = "Studio"
    val devices = mutableSetOf<String>()

    /** Where another Mac answers, which knows nobody. */
    var stranger: String? = null
    var refusal: CoreError? = null
    var pairMs = 100L

    /** The network swallows everything, without a word. */
    var dead = false

    val connects = mutableListOf<String>()
    val requests = mutableListOf<Request>()
    val open = mutableMapOf<Long, Channel<Event>>()
    private var last = 0L

    fun send(event: Event) = open.values.forEach { it.trySend(event) }

    /** The Mac goes, and with it every session. */
    fun vanish() {
        addrs = emptySet()
        send(Event.Closed("the Mac closed the connection"))
    }

    override suspend fun pair(addrs: List<String>, code: String, deviceName: String, timeoutMs: Long): Answer<Paired> {
        delay(pairMs)
        val at = addrs.firstOrNull { it in this.addrs } ?: return failed(CoreError.NOT_ANSWERING)
        if (this.code == null) return failed(CoreError.PAIRING_NOT_OPEN)
        if (this.code != code) return failed(CoreError.WRONG_CODE)
        val id = "device ${devices.size + 1}"
        devices += id
        return Answer.Ok(Paired(id, "key", name, at))
    }

    override suspend fun connect(
        addr: String,
        credentials: Credentials,
        appVersion: String,
        timeoutMs: Long,
    ): Answer<Session> {
        connects += addr
        delay(10)
        if (addr == stranger) return failed(CoreError.UNPAIRED)
        if (addr !in addrs || dead) return failed(CoreError.NOT_ANSWERING)
        if (credentials.deviceId !in devices) return failed(CoreError.UNPAIRED)
        open[++last] = Channel(Channel.UNLIMITED)
        return Answer.Ok(Session(last, name))
    }

    override suspend fun request(handle: Long, request: Request, timeoutMs: Long): Answer<Unit> {
        if (dead) {
            delay(timeoutMs)
            return failed(CoreError.TIMED_OUT)
        }
        val session = open[handle] ?: return failed(CoreError.CLOSED)
        requests += request
        refusal?.let { return Answer.Failed(it) }
        when (request) {
            Request.Watch -> session.send(Event.Changed(Workspace(emptyList())))
            Request.Forget -> devices.clear()
            else -> Unit
        }
        return Answer.Ok(Unit)
    }

    override suspend fun nextEvent(handle: Long, timeoutMs: Long): Event? {
        val session = open[handle] ?: return Event.Closed("closed")
        return withTimeoutOrNull(timeoutMs) { session.receive() }
    }

    override suspend fun close(handle: Long) {
        open.remove(handle)?.trySend(Event.Closed("closed"))
    }

    /** What the library makes of a link is tested in `android/core`; this knows the one of [LINK]. */
    override suspend fun parsePairingLink(text: String): Answer<PairingLink> =
        if (text == LINK) {
            CoreJson.answer(
                """{"ok":true,"addrs":["192.168.1.20:47600","100.64.0.7:47600"],"code":"K7MPQ2","mac_name":"Studio"}""",
            )
        } else {
            failed(CoreError.OTHER)
        }

    private fun failed(kind: String) = Answer.Failed(CoreError(kind))

    companion object {
        const val LAN = "192.168.1.20:47600"
        const val TAILSCALE = "100.64.0.7:47600"
        const val LINK = "nyx://pair?h=192.168.1.20,100.64.0.7&p=47600&c=K7MPQ2&n=Studio"
    }
}

internal class MemoryStore(private var pairing: Pairing? = null) : PairingStore {
    private var addresses = pairing?.addresses.orEmpty()

    override fun mac() = pairing?.mac

    override fun load() = pairing

    override fun save(pairing: Pairing) {
        this.pairing = pairing
        addresses = pairing.addresses
    }

    override fun forget() {
        pairing = null
    }

    override fun lastAddresses() = addresses
}

/** Finds [macs] a moment after it begins to look. */
internal class ScriptedNetwork(var macs: List<List<String>> = emptyList()) : Discovery {
    override fun macs(): Flow<List<String>> = flow {
        delay(300)
        macs.forEach { emit(it) }
        delay(Long.MAX_VALUE)
    }
}
