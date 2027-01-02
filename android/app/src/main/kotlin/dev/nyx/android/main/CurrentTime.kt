package dev.nyx.android.main

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay

/**
 * The Unix time in seconds, renewed often enough for texts that count minutes, while the app is in view. It is
 * also renewed with [data], so that something that has just begun never seems to lie ahead of the clock.
 */
@Composable
fun currentTime(data: Any?): Long {
    val owner = LocalLifecycleOwner.current
    val now by produceState(clock(), owner, data) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                value = clock()
                delay(10_000)
            }
        }
    }
    return now
}

/** The Unix time in seconds, by the clock of the phone. */
internal fun clock(): Long = System.currentTimeMillis() / 1000
