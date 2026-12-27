package dev.nyx.android

import android.app.Application
import android.os.Build
import android.provider.Settings
import dev.nyx.android.agent.voice.PhoneVoiceSource
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.changes.WrapStore
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.SwitchLink
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.WaitingAsks
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.link.fake.FakeTerminalLink
import dev.nyx.android.link.real.realMac
import dev.nyx.android.notify.LinkServiceControl
import dev.nyx.android.notify.NoticeBoard
import dev.nyx.android.settings.PhoneVoiceLanguages
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.settings.VoiceLanguages
import dev.nyx.android.voice.AndroidSpeech
import dev.nyx.android.voice.spokenLanguage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow

/** What lives as long as the app, wired by hand. */
class AppContainer(app: Application) {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val mac = realMac(app, phoneName(app), BuildConfig.VERSION_NAME)

    /** How the app reaches the Mac. Everybody holds this one; only the debug menu changes what is behind it. */
    val link = SwitchLink(mac.link, scope)

    private class Samples(
        val agents: AgentLink,
        val git: GitLink,
        val findings: FindingsLink,
        val terminals: TerminalLink,
        val look: LookLink,
    )

    private val samples by lazy {
        Samples(
            FakeAgentLink(scope, link),
            FakeGitLink(scope),
            FakeFindingsLink(scope),
            FakeTerminalLink(scope, link, edit = { link.sample.value?.change(it) }),
            FakeLookLink(scope, link),
        )
    }
    private val sampling get() = link.sample.value != null

    /** What is in the panes and repositories of the Mac, or of the sample while [link] is one. Not to be kept. */
    val agents: AgentLink get() = if (sampling) samples.agents else mac.agents
    val git: GitLink get() = if (sampling) samples.git else mac.git
    val findings: FindingsLink get() = if (sampling) samples.findings else mac.findings
    val terminals: TerminalLink get() = if (sampling) samples.terminals else mac.terminals
    val look: LookLink get() = if (sampling) samples.look else mac.look

    val settings = SettingsStore.of(app, scope)

    /** Hears the replies that are spoken. */
    val replyVoice: VoiceSource = PhoneVoiceSource(
        scope,
        spoken = { spokenLanguage(settings.settings.value.voiceLanguage) },
        listener = { AndroidSpeech(app, it) },
    )

    val asks = WaitingAsks({ agents }, link.sampleWorkspace, scope)
    val wraps = WrapStore(app)
    val voices: VoiceLanguages = PhoneVoiceLanguages(app)
    val notices = NoticeBoard(app, link, asks, settings)

    /** A text that should be a pairing link, scanned, pasted, shared or opened, until the user has decided on it. */
    val pairLink = MutableStateFlow<String?>(null)

    init {
        LinkServiceControl(app, link, scope)
    }

    /** Shows sample content in place of the Mac, until the app is started again. */
    fun useSample(sample: Boolean) {
        if (BuildConfig.SAMPLES) link.sample.value = if (sample) FakeLink(scope) else null
    }
}

/** As the user calls the phone, so that they know it in the list on the Mac. */
private fun phoneName(app: Application): String =
    Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL
