package dev.nyx.android.link.fake

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** The details of the Mac behind a [FakeLink], whose state is [link]. */
class FakeMacInfo(
    link: StateFlow<LinkState>,
    scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) {
    private val _mac = MutableStateFlow<MacInfo?>(null)
    val mac: StateFlow<MacInfo?> = _mac.asStateFlow()

    init {
        scope.launch {
            link.collect { state ->
                _mac.value = when (state) {
                    is LinkState.JustPaired -> known().copy(lastSeen = null)
                    is LinkState.Connected -> known().copy(lastSeen = null)
                    is LinkState.Reconnecting -> known().let { it.copy(lastSeen = state.lastSeen ?: it.lastSeen ?: now()) }
                    is LinkState.VersionMismatch -> known().copy(lastSeen = null)
                    is LinkState.NotKnown -> known()
                    else -> null
                }
            }
        }
    }

    private fun known() = _mac.value
        ?: MacInfo("macbook-pro", "100.64.0.12", MacInfo.Route.Tailscale, pairedAt = now(), lastSeen = null)
}
