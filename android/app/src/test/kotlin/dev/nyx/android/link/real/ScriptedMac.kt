package dev.nyx.android.link.real

import dev.nyx.android.link.Upload
import dev.nyx.android.link.Workspace
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/** A Mac behind the calls of the library: what it knows, and everything that was asked of it. */
internal class ScriptedMac : Core {
    /** Where it answers. */
    var addrs = setOf(NAME)
    var code: String? = "K7MPQ2"
    var name = "Studio"
    val devices = mutableSetOf<String>()

    /** Set when it speaks another version. */
    var otherVersion = false

    /** Too many wrong codes were tried. */
    var blocked = false
    var refusal: CoreError? = null
    var pairMs = 100L
    var requestMs = 0L

    /** How long it takes to open a session. */
    var connectMs = 10L

    /** What it calls its run. */
    var run: String? = null
    var features = listOf("term", "term_pictures", "agent", "git", "findings", "look", "upload", "upload_files", "git_discard", "agent_like", "new_session", "workspaces", "tab_menu", "usage", "council")

    /** What it says to a request. */
    var replies: (Request) -> Answer<JsonElement> = { Answer.Ok(JsonNull) }

    /** The network swallows everything, without a word. */
    var dead = false

    val connects = mutableListOf<String>()
    val requests = mutableListOf<Request>()

    /** How many came at once each time. */
    val batches = mutableListOf<Int>()
    val open = mutableMapOf<Long, Channel<Event>>()
    private val owners = mutableMapOf<Long, String>()
    private var last = 0L
    private var paired = 0

    /** What there is, as a new session is told. */
    var workspace = Workspace(emptyList())

    fun send(event: Event) = open.values.forEach { it.trySend(event) }

    /** The Mac goes, and with it every session. */
    fun vanish() {
        addrs = emptySet()
        send(Event.Closed)
    }

    override suspend fun pair(addrs: List<String>, code: String, deviceName: String, timeoutMs: Long): Answer<Paired> {
        delay(pairMs)
        val at = addrs.firstOrNull { it in this.addrs } ?: return failed(CoreError.NOT_ANSWERING)
        if (otherVersion) return failed(CoreError.VERSION)
        if (blocked) return failed(CoreError.BUSY)
        if (this.code == null) return failed(CoreError.PAIRING_NOT_OPEN)
        if (this.code != code) return failed(CoreError.WRONG_CODE)
        val id = "new device ${++paired}"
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
        delay(minOf(connectMs, timeoutMs))
        if (addr !in addrs || dead || connectMs > timeoutMs) return failed(CoreError.NOT_ANSWERING)
        if (otherVersion) return failed(CoreError.VERSION)
        if (credentials.deviceId !in devices) return failed(CoreError.UNPAIRED)
        open[++last] = Channel(Channel.UNLIMITED)
        owners[last] = credentials.deviceId
        return Answer.Ok(Session(last, name, features, run = run))
    }

    override suspend fun request(handle: Long, request: Request, timeoutMs: Long): Answer<JsonElement> {
        if (dead) {
            delay(timeoutMs)
            return failed(CoreError.TIMED_OUT)
        }
        val session = open[handle] ?: return failed(CoreError.CLOSED)
        requests += request
        refusal?.let { return Answer.Failed(it) }
        when (request) {
            Request.Watch -> session.send(Event.Changed(workspace))
            Request.Forget -> devices.remove(owners[handle])
            else -> Unit
        }
        delay(requestMs)
        return replies(request)
    }

    override suspend fun requestAll(handle: Long, requests: List<Request>, timeoutMs: Long): List<Answer<JsonElement>> {
        batches += requests.size
        // They are on their way together.
        val wait = requestMs
        requestMs = 0
        delay(wait)
        return requests.map { request(handle, it, timeoutMs) }.also { requestMs = wait }
    }

    /** What it says to a picture, once it has all of it. */
    var takes: (Upload) -> Answer<Uploaded> = { Answer.Ok(Uploaded("picture ${uploads.size}")) }
    val uploads = mutableListOf<Upload>()
    var uploading = 0

    override suspend fun upload(handle: Long, what: Upload, timeoutMs: Long, onSent: (Int) -> Unit): Answer<Uploaded> {
        if (handle !in open) return failed(CoreError.CLOSED)
        uploading++
        try {
            for (part in 1..4) {
                delay(100)
                if (handle !in open || addrs.isEmpty()) return failed(CoreError.CLOSED)
                onSent(what.size * part / 4)
            }
        } finally {
            uploading--
        }
        uploads += what
        return takes(what)
    }

    override suspend fun nextEvent(handle: Long, timeoutMs: Long): Event? {
        val session = open[handle] ?: return Event.Closed
        return withTimeoutOrNull(timeoutMs) { session.receive() }
    }

    override suspend fun close(handle: Long) {
        open.remove(handle)?.trySend(Event.Closed)
    }

    /** What the library makes of a link is tested in `android/core`; this knows [LINK] and [LAN_LINK]. */
    override suspend fun parsePairingLink(text: String): Answer<PairingLink> = when (text) {
        LINK -> Answer.Ok(PairingLink(listOf(NAME, "192.168.1.20:47600", TAILSCALE), "K7MPQ2", "Studio"))
        LAN_LINK -> Answer.Ok(PairingLink(listOf("192.168.1.20:47600"), "K7MPQ2", "Studio"))
        else -> failed(CoreError.OTHER)
    }

    /** What the library makes of an act is tested there; this knows as much of it as the link needs. */
    override suspend fun councilTaps(kept: String, step: CouncilStep): Answer<CouncilStepped> {
        steps += step
        return tapRules(kept, step)
    }

    val steps = mutableListOf<CouncilStep>()

    private fun failed(kind: String) = Answer.Failed(CoreError(kind))

    companion object {
        const val NAME = "studio.tail1234.ts.net:47600"
        const val TAILSCALE = "100.64.0.7:47600"
        const val LINK = "nyx://pair?h=studio.tail1234.ts.net,192.168.1.20,100.64.0.7&p=47600&c=K7MPQ2&n=Studio"
        const val LAN_LINK = "nyx://pair?h=192.168.1.20&p=47600&c=K7MPQ2&n=Studio"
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

internal class ScriptedNetwork(var online: Boolean = true, var tailscale: Boolean = true) : PhoneNetwork {
    override fun online() = online
    override fun tailscale() = tailscale
}
