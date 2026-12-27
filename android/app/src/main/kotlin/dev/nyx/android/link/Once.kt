package dev.nyx.android.link

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Does what a button asks for one time, however fast it is tapped: an agent would do the work twice. */
class Once(private val scope: CoroutineScope) {
    private val going = mutableSetOf<Any>()

    /** [key] tells one button from another. False when the last one is not over: then nothing is done. */
    fun run(key: Any, what: suspend () -> Unit): Boolean {
        if (!going.add(key)) return false
        scope.launch {
            try {
                what()
                // A Mac in the same room answers between two taps.
                delay(AGAIN_MS)
            } finally {
                going -= key
            }
        }
        return true
    }

    private companion object {
        const val AGAIN_MS = 1_000L
    }
}
