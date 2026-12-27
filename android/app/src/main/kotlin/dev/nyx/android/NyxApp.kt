package dev.nyx.android

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.debug.DebugMenuHost
import dev.nyx.android.design.Nyx
import dev.nyx.android.link.LinkState
import dev.nyx.android.main.MainScreen
import dev.nyx.android.pair.PairFlow

/** Pairing until the Mac is connected, its workspace from then on. */
@Composable
fun NyxApp(container: AppContainer) {
    val state by container.link.state.collectAsStateWithLifecycle()
    DebugMenuHost(container.link) {
        AnimatedContent(
            targetState = state,
            modifier = Modifier.fillMaxSize().background(Nyx.colors.background),
            transitionSpec = { fadeIn(tween(220)) togetherWith fadeOut(tween(140)) },
            // A dropped link is still the same workspace: only the pairing screens and the workspace swap.
            contentKey = { it.macName != null },
            label = "link",
        ) { shown ->
            val macName = shown.macName
            if (macName == null) {
                PairFlow(container.link, shown)
            } else {
                MainScreen(
                    container.link,
                    container.themes,
                    macName,
                    online = shown is LinkState.Connected,
                    agents = container.agents,
                    replyVoice = container.replyVoice,
                )
            }
        }
    }
}

/** The Mac whose workspace is shown, or null while there is none. */
private val LinkState.macName: String?
    get() = when (this) {
        is LinkState.Connected -> macName
        is LinkState.Reconnecting -> macName
        else -> null
    }
