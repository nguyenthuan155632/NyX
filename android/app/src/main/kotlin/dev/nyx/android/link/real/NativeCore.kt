package dev.nyx.android.link.real

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async

/** [Core] by way of the library. The blocking calls run on threads that may wait. */
internal class NativeCore : Core {
    private val threads = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override suspend fun pair(addrs: List<String>, code: String, deviceName: String, timeoutMs: Long) =
        blocking { CoreJson.answer<Paired>(Native.pair(CoreJson.write(addrs), code, deviceName, timeoutMs)) }

    override suspend fun connect(addr: String, credentials: Credentials, appVersion: String, timeoutMs: Long) =
        blocking {
            CoreJson.answer<Session>(Native.connect(addr, CoreJson.write(credentials), appVersion, timeoutMs))
        }

    override suspend fun request(handle: Long, request: Request, timeoutMs: Long) =
        blocking { CoreJson.reply(Native.request(handle, CoreJson.write(request), timeoutMs)) }

    override suspend fun requestAll(handle: Long, requests: List<Request>, timeoutMs: Long) =
        blocking { CoreJson.replies(Native.requestAll(handle, CoreJson.writeAll(requests), timeoutMs), requests.size) }

    override suspend fun nextEvent(handle: Long, timeoutMs: Long) =
        blocking { Native.nextEvent(handle, timeoutMs)?.let(CoreJson::event) }

    override suspend fun close(handle: Long) = blocking { Native.close(handle) }

    override suspend fun parsePairingLink(text: String) =
        blocking { CoreJson.answer<PairingLink>(Native.parsePairingLink(text)) }

    /**
     * A caller that is cancelled goes on at once, while the call itself runs to its end: nothing can stop it
     * from here, except closing the session it waits on.
     */
    private suspend fun <T> blocking(call: () -> T): T = threads.async { call() }.await()
}
