package dev.nyx.android.link

import androidx.compose.runtime.Composable
import androidx.lifecycle.compose.LifecycleStartEffect
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest

/**
 * Whether the page of a model is on the screen. The Mac watches what the app reads, so a model reads only then: it
 * lives on when the app goes to the background, where the link is kept for the notifications.
 */
class Shown {
    private val pages = MutableStateFlow(true)

    /** Hands what [flow] has to [take] while the page is shown. */
    suspend fun <T> read(flow: Flow<T>, take: suspend (T) -> Unit) = pages.collectLatest { if (it) flow.collect(take) }

    fun turn(on: Boolean) {
        pages.value = on
    }
}

/** Ties [shown] to the page that calls this. */
@Composable
fun WhileShown(shown: Shown) = LifecycleStartEffect(shown) {
    shown.turn(true)
    onStopOrDispose { shown.turn(false) }
}
