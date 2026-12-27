package dev.nyx.android.link.real

/**
 * The functions of the Rust library in `android/core`, whose `calls.rs` says what each takes and gives. They
 * block, so they are called through [NativeCore] only.
 */
internal object Native {
    init {
        System.loadLibrary("nyx_core")
    }

    external fun pair(addrs: String, code: String, deviceName: String, timeoutMs: Long): String?

    external fun connect(addr: String, credentials: String, appVersion: String, timeoutMs: Long): String?

    external fun request(handle: Long, request: String, timeoutMs: Long): String?

    external fun requestAll(handle: Long, requests: String, timeoutMs: Long): String?

    external fun nextEvent(handle: Long, timeoutMs: Long): String?

    external fun close(handle: Long)

    external fun parsePairingLink(text: String): String?
}
