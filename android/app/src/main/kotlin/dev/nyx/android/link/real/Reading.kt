package dev.nyx.android.link.real

import dev.nyx.android.link.Loaded
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** Calls [begin] when somebody collects [flow] and [end] when nobody does any more. */
internal fun Wire.whileRead(flow: MutableStateFlow<*>, begin: () -> Unit, end: () -> Unit) {
    scope.launch {
        flow.subscriptionCount.map { it > 0 }.distinctUntilChanged().dropWhile { !it }.collect { if (it) begin() else end() }
    }
}

/** The Mac cannot be asked again. */
internal fun <T> Loaded<T>.old(): Loaded<T> = if (this is Loaded.Ready) copy(stale = true) else this

/** The Mac says that it is still so. */
internal fun <T> Loaded<T>.freshAt(now: Long): Loaded<T> =
    if (this is Loaded.Ready) copy(stale = false, readAt = now) else this
