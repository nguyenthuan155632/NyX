package dev.nyx.android.link.real

import dev.nyx.android.link.Workspace
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonClassDiscriminator

/** The remote as the Rust library has it. Every call suspends for as long as it takes. */
internal interface Core {
    /** One try at the [code]: the first of [addrs] where a Mac answers is the one. */
    suspend fun pair(addrs: List<String>, code: String, deviceName: String, timeoutMs: Long): Answer<Paired>

    /** Whoever gets a session has to [close] it, also after it ended. */
    suspend fun connect(addr: String, credentials: Credentials, appVersion: String, timeoutMs: Long): Answer<Session>

    suspend fun request(handle: Long, request: Request, timeoutMs: Long): Answer<Unit>

    /** Null when nothing came in time. A session that is over says so every time. */
    suspend fun nextEvent(handle: Long, timeoutMs: Long): Event?

    suspend fun close(handle: Long)

    suspend fun parsePairingLink(text: String): Answer<PairingLink>
}

internal sealed interface Answer<out T> {
    data class Ok<T>(val value: T) : Answer<T>

    data class Failed(val error: CoreError) : Answer<Nothing>
}

/** [kind] is one of the constants, or one this app does not know. [text] says more for some. */
@Serializable
internal data class CoreError(val kind: String, val text: String? = null) {
    companion object {
        const val NOT_ANSWERING = "not_answering"
        const val PAIRING_NOT_OPEN = "pairing_not_open"
        const val WRONG_CODE = "wrong_code"
        const val UNPAIRED = "unpaired"
        const val VERSION = "version"
        const val BUSY = "busy"
        const val CLOSED = "closed"
        const val TIMED_OUT = "timed_out"
        const val REFUSED = "refused"
        const val OTHER = "other"
    }
}

/** How this phone proves which one it is. [key] is a secret, and is not printed. */
@Serializable
internal data class Credentials(@SerialName("device_id") val deviceId: String, val key: String) {
    override fun toString() = "Credentials($deviceId)"
}

@Serializable
internal data class Paired(
    @SerialName("device_id") val deviceId: String,
    val key: String,
    @SerialName("mac_name") val macName: String,
    /** Where the Mac answered. */
    val addr: String,
) {
    val credentials get() = Credentials(deviceId, key)

    override fun toString() = "Paired($deviceId, $macName, $addr)"
}

@Serializable
internal data class Session(val handle: Long, val mac: String)

@Serializable
internal data class PairingLink(val addrs: List<String>, val code: String, @SerialName("mac_name") val macName: String)

/** What the app asks of the Mac, as the protocol writes it. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
internal sealed interface Request {
    @Serializable
    @SerialName("watch")
    data object Watch : Request

    @Serializable
    @SerialName("ping")
    data object Ping : Request

    @Serializable
    @SerialName("forget")
    data object Forget : Request

    @Serializable
    @SerialName("new_tab")
    data class NewTab(val window: Long) : Request

    @Serializable
    @SerialName("answer")
    data class Answer(val pane: Long, val text: String) : Request
}

/** What the Mac sends on its own. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
internal sealed interface Event {
    @Serializable
    @SerialName("workspace")
    data class Changed(val workspace: Workspace) : Event

    @Serializable
    @SerialName("closed")
    data class Closed(val reason: String) : Event
}
