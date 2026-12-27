package dev.nyx.android.link.fake

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
import dev.nyx.android.link.MacInfoSource
import dev.nyx.android.link.NyxLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** The details of the Mac behind a [FakeLink], which [link] does not tell by itself. */
class FakeMacInfo(
    link: NyxLink,
    scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : MacInfoSource {
    private val _mac = MutableStateFlow<MacInfo?>(null)
    override val mac: StateFlow<MacInfo?> = _mac.asStateFlow()

    init {
        scope.launch {
            link.state.collect { state ->
                _mac.value = when (state) {
                    is LinkState.JustPaired -> known(state.macName).copy(lastSeen = null)
                    is LinkState.Connected -> known(state.macName).copy(lastSeen = null)
                    is LinkState.Reconnecting -> known(state.macName).let { it.copy(lastSeen = state.lastSeen ?: it.lastSeen ?: now()) }
                    is LinkState.VersionMismatch -> known(state.macName).copy(lastSeen = null)
                    else -> null
                }
            }
        }
    }

    private fun known(name: String) = _mac.value
        ?: MacInfo(name, "macbook-pro", "100.64.0.12", MacInfo.Route.Tailscale, pairedAt = now(), lastSeen = null)
}
