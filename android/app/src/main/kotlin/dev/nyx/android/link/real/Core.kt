package dev.nyx.android.link.real

import dev.nyx.android.link.Limits
import dev.nyx.android.link.Upload
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

/** The remote as the Rust library has it. Every call suspends for as long as it takes. */
internal interface Core {
    /** One try at the [code]: the first of [addrs] where a Mac answers is the one. */
    suspend fun pair(addrs: List<String>, code: String, deviceName: String, timeoutMs: Long): Answer<Paired>

    /** Whoever gets a session has to [close] it, also after it ended. */
    suspend fun connect(addr: String, credentials: Credentials, appVersion: String, timeoutMs: Long): Answer<Session>

    /** The reply of the Mac: what was asked for, or null in JSON when there is nothing to say. */
    suspend fun request(handle: Long, request: Request, timeoutMs: Long): Answer<JsonElement>

    /** The same for several, which the Mac gets in this order and at once. There is an answer for each. */
    suspend fun requestAll(handle: Long, requests: List<Request>, timeoutMs: Long): List<Answer<JsonElement>>

    /**
     * Sends a picture. [timeoutMs] is for each step of it, and [onSent] hears on any thread how many bytes the Mac has. It
     * ends early when the caller is cancelled, who goes on once it did.
     */
    suspend fun upload(handle: Long, what: Upload, timeoutMs: Long, onSent: (Int) -> Unit): Answer<Uploaded>

    /** Null when nothing came in time. A session that is over says so every time. */
    suspend fun nextEvent(handle: Long, timeoutMs: Long): Event?

    suspend fun close(handle: Long)

    suspend fun parsePairingLink(text: String): Answer<PairingLink>

    /** What becomes of what was done to Councils here, [kept] as the last [CouncilStepped.taps] or empty, by a [step]. Nothing is sent by it. */
    suspend fun councilTaps(kept: String, step: CouncilStep): Answer<CouncilStepped>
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
internal data class Session(val handle: Long, val mac: String, val features: List<String> = emptyList(), val limits: Limits? = null, val run: String? = null)

/** [file] is the word for a file that is on the Mac now. */
@Serializable
internal data class Uploaded(val file: String)

@Serializable
internal data class PairingLink(val addrs: List<String>, val code: String, @SerialName("mac_name") val macName: String)
