package dev.nyx.android

import android.app.Application
import dev.nyx.android.agent.voice.FakeVoiceSource
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.changes.WrapStore
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.MacInfoSource
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.WaitingAsks
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeMacInfo
import dev.nyx.android.notify.LinkServiceControl
import dev.nyx.android.notify.NoticeBoard
import dev.nyx.android.settings.PhoneVoiceLanguages
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.settings.VoiceLanguages
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** What lives as long as the app, wired by hand. */
class AppContainer(app: Application) {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** The one line that decides how the app reaches the Mac. */
    val link: NyxLink = FakeLink(scope)

    /** The same for the conversations of its agents. */
    val agents: AgentLink = FakeAgentLink(scope, link)

    /** The same for the Git panel and the reviews. */
    val git: GitLink = FakeGitLink(scope)
    val findings: FindingsLink = FakeFindingsLink(scope)

    /** Hears the replies that are spoken. */
    val replyVoice: VoiceSource = FakeVoiceSource(scope)

    val settings = SettingsStore.of(app, scope)

    val macs: MacInfoSource = FakeMacInfo(link, scope)
    val asks = WaitingAsks(agents, link, scope)
    val wraps = WrapStore(app)
    val voices: VoiceLanguages = PhoneVoiceLanguages(app)
    val notices = NoticeBoard(app, link, asks, settings)

    init {
        LinkServiceControl(app, link, scope)
    }
}
