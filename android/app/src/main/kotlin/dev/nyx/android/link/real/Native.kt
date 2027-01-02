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

    external fun upload(
        handle: Long,
        path: String,
        kind: String,
        mime: String,
        name: String,
        timeoutMs: Long,
        progress: Progress,
    ): String?

    /** The library calls it back while it sends, on the thread that called [upload]. */
    fun interface Progress {
        /** The Mac has [there] bytes. False ends it. */
        fun goesOn(there: Long): Boolean
    }

    external fun nextEvent(handle: Long, timeoutMs: Long): String?

    external fun close(handle: Long)

    external fun parsePairingLink(text: String): String?

    external fun councilTaps(kept: String, step: String): String?
}
