package dev.nyx.android.link

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Does what a button asks for one time, however fast it is tapped: an agent would do the work twice. */
class Once(private val scope: CoroutineScope) {
    private val going = mutableSetOf<Any>()

    /** [key] tells one button from another. */
    fun run(key: Any, what: suspend () -> Unit) {
        if (!going.add(key)) return
        scope.launch {
            try {
                what()
                // A Mac in the same room answers between two taps.
                delay(AGAIN_MS)
            } finally {
                going -= key
            }
        }
    }

    private companion object {
        const val AGAIN_MS = 1_000L
    }
}
