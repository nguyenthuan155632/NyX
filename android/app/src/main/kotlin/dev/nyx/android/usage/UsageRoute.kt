package dev.nyx.android.usage

import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import dev.nyx.android.AppContainer
import dev.nyx.android.link.LinkState
import dev.nyx.android.main.backFrom
import dev.nyx.android.main.currentTime
import dev.nyx.android.main.from
import kotlinx.serialization.Serializable

@Serializable
data object UsageRoute

/** How much of their limits the agents have used. */
fun NavGraphBuilder.usagePage(nav: NavHostController, container: AppContainer, macName: String, bottom: Dp, openSettings: () -> Unit) {
    composable<UsageRoute> { entry ->
        val link by container.link.state.collectAsStateWithLifecycle()
        val sample by container.link.sample.collectAsStateWithLifecycle()
        val model = usageModel(container, sample != null)
        val online = link is LinkState.Connected
        val now = currentTime(model.usage)
        val owner = LocalLifecycleOwner.current
        LaunchedEffect(model, online) {
            if (online) owner.repeatOnLifecycle(Lifecycle.State.STARTED) { model.read() } else model.lost()
        }
        // A window that is over while it is shown is asked for again, until the Mac knows the next one.
        val outdated = online && model.isOutdated(now)
        LaunchedEffect(model, outdated) {
            if (outdated) owner.repeatOnLifecycle(Lifecycle.State.STARTED) { model.keepReading() }
        }
        UsageScreen(
            UsageView(macName, online, (link as? LinkState.Reconnecting)?.lastSeen, model.usage, model.busy, model.refused, now, model.ahead),
            bottom,
            UsageActions(nav.backFrom(entry), model::refresh, model::readAgain, container.link::retry) { nav.from(entry, openSettings) },
        )
    }
}
