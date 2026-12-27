package dev.nyx.android.link.fake

import dev.nyx.android.link.Ask
import dev.nyx.android.link.AskSource
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
import dev.nyx.android.link.MacInfoSource
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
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
                    is LinkState.Reconnecting -> known(state.macName).let { it.copy(lastSeen = it.lastSeen ?: now()) }
                    else -> null
                }
            }
        }
    }

    private fun known(name: String) = _mac.value
        ?: MacInfo(name, "macbook-pro", "100.64.0.12", MacInfo.Route.Tailscale, pairedAt = now(), lastSeen = null)
}

/** Knows the details of the sample questions, wherever they are asked. */
class FakeAsks(link: NyxLink, scope: CoroutineScope) : AskSource {
    override val asks: StateFlow<Map<Long, Ask>> =
        link.workspace.map(::asksIn).stateIn(scope, SharingStarted.Eagerly, asksIn(link.workspace.value))

    private fun asksIn(workspace: Workspace?): Map<Long, Ask> = workspace?.windows.orEmpty()
        .flatMap { it.tabs }
        .flatMap { it.panes }
        .filter { it.state == Pane.State.Waiting }
        .mapNotNull { pane -> SampleAsks.All.find { it.question == pane.question }?.let { pane.id to it } }
        .toMap()
}

/** The questions of the notification designs. */
object SampleAsks {
    val Migration = Ask.Permission("Run the database migration on staging?", "pnpm db:migrate --env staging")
    val Sessions = Ask.Choice(
        "How should expired sessions behave?",
        listOf(
            Ask.Option("Refresh the session quietly", "1", "Refresh"),
            Ask.Option("Send the user to sign in", "2", "Sign in"),
            Ask.Option("Show what expired and ask", "3", "Ask"),
        ),
    )
    val Push = Ask.Permission(
        "Push to origin and overwrite main?",
        "git push --force origin main",
        risky = true,
        wish = "wants to push",
    )
    val All = listOf(Migration, Sessions, Push)
}
