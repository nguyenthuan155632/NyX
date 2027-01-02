package dev.nyx.android

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.attach.SharedFilesHost
import dev.nyx.android.debug.DebugMenuHost
import dev.nyx.android.design.Nyx
import dev.nyx.android.home.HintBar
import dev.nyx.android.home.ProblemBar
import dev.nyx.android.link.LinkState
import dev.nyx.android.main.MainScreen
import dev.nyx.android.notify.NoticeHost
import dev.nyx.android.notify.pairedMac
import dev.nyx.android.pair.PairFlow
import dev.nyx.android.pair.PairLinkHost

/** Pairing until the Mac is connected, its workspace from then on. */
@Composable
fun NyxApp(container: AppContainer) {
    val link = container.link
    val state by link.state.collectAsStateWithLifecycle()
    val sample by link.sample.collectAsStateWithLifecycle()
    var hadMac by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(state) { if (state.macName != null) hadMac = true }
    DebugMenuHost(sample, container.findings, container.uploads, container.council, container::useSample) {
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
                PairFlow(link, shown, unpaired = hadMac, onLink = { container.pairLink.value = it })
            } else {
                NoticeHost(container) { MainScreen(container, macName, online = shown is LinkState.Connected) }
            }
        }
        PairLinkHost(link, container.pairLink, paired = state.pairedMac)
        SharedFilesHost(
            link,
            container.shared,
            onAgent = { pane, shared -> container.outbox.run { agent(pane).bring(shared.map { source(it) }) } },
            onTerminal = { pane, shared -> container.outbox.run { terminal(pane).send(source(shared)) } },
            onOpen = { container.notices.request.value = it },
        )
        ProblemBar(link.problems)
        HintBar(container.hints)
    }
}

/** The Mac whose workspace is shown, or null while there is none. */
private val LinkState.macName: String?
    get() = when (this) {
        is LinkState.Connected -> macName
        is LinkState.Reconnecting -> macName
        is LinkState.VersionMismatch -> macName
        is LinkState.NotKnown -> macName
        else -> null
    }
