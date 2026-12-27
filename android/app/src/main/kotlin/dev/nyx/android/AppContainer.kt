package dev.nyx.android

import android.content.Context
import dev.nyx.android.agent.voice.FakeVoiceSource
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.settings.ThemeStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** What lives as long as the app, wired by hand. */
class AppContainer(context: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** The one line that decides how the app reaches the Mac. */
    val link: NyxLink = FakeLink(scope)

    val themes = ThemeStore(context)

    /** The same for the conversations of its agents. */
    val agents: AgentLink = FakeAgentLink(scope, link)

    /** Hears the replies that are spoken. */
    val replyVoice: VoiceSource = FakeVoiceSource(scope)
}
