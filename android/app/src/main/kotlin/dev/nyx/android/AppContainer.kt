package dev.nyx.android

import android.app.Application
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import dev.nyx.android.agent.NewSessions
import dev.nyx.android.attach.Incoming
import dev.nyx.android.attach.Outbox
import dev.nyx.android.attach.PictureFiles
import dev.nyx.android.attach.Preparer
import dev.nyx.android.changes.WrapStore
import dev.nyx.android.link.AgentLink
import dev.nyx.android.council.CouncilSeen
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.SwitchLink
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.UsageLink
import dev.nyx.android.link.WaitingAsks
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeAlbum
import dev.nyx.android.link.fake.FakeCouncilLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.link.fake.FakeTabsLink
import dev.nyx.android.link.fake.FakeTerminalLink
import dev.nyx.android.link.fake.FakeUploadLink
import dev.nyx.android.link.fake.FakeUsageLink
import dev.nyx.android.link.real.realMac
import dev.nyx.android.notify.LinkServiceControl
import dev.nyx.android.notify.NoticeBoard
import dev.nyx.android.settings.PhoneVoiceLanguages
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.terminal.pictures.ShotMemory
import dev.nyx.android.settings.VoiceLanguages
import dev.nyx.android.voice.AndroidRecognisers
import dev.nyx.android.voice.Dictation
import dev.nyx.android.voice.Voice
import dev.nyx.android.voice.spokenLanguage
import dev.nyx.android.words.ResourceWords
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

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
        val tabs: FakeTabsLink,
        val uploads: UploadLink,
        val usage: UsageLink,
        val council: CouncilLink,
        val outbox: Outbox,
    )

    /** For what is said where no page is at hand. */
    val words: Words = ResourceWords(app.resources)

    private val samples by lazy {
        val album = FakeAlbum()
        val agents = FakeAgentLink(scope, link, album, edit = { link.sample.value?.change(it) })
        val terminals = FakeTerminalLink(scope, link, edit = { link.sample.value?.change(it) })
        val uploads = FakeUploadLink(link, album, agents, terminals)
        Samples(
            agents,
            FakeGitLink(scope),
            FakeFindingsLink(scope),
            terminals,
            FakeLookLink(scope, link),
            FakeTabsLink(scope, link, agents, edit = { link.sample.value?.change(it) }),
            uploads,
            FakeUsageLink(link),
            FakeCouncilLink(scope, link),
            Outbox(scope, words, link, { uploads }, preparer, pictureFiles),
        )
    }
    private val sampling get() = link.sample.value != null

    /** What is in the panes and repositories of the Mac, or of the sample while [link] is one. Not to be kept. */
    val agents: AgentLink get() = if (sampling) samples.agents else mac.agents
    val git: GitLink get() = if (sampling) samples.git else mac.git
    val findings: FindingsLink get() = if (sampling) samples.findings else mac.findings
    val terminals: TerminalLink get() = if (sampling) samples.terminals else mac.terminals
    val tabs: TabsLink get() = if (sampling) samples.tabs else mac.tabs
    val look: LookLink get() = if (sampling) samples.look else mac.look
    val uploads: UploadLink get() = if (sampling) samples.uploads else mac.uploads
    val usage: UsageLink get() = if (sampling) samples.usage else mac.usage
    val council: CouncilLink get() = if (sampling) samples.council else mac.council

    /** How far each of its Councils was seen here. */
    val councilSeen = CouncilSeen(app)

    val settings = SettingsStore.of(app, scope)

    private val pictureFiles = PictureFiles(app)
    private val preparer = Preparer(app, pictureFiles, size = { settings.settings.value.pictureSize }, limits = { link.limits.value })
    private val macOutbox = Outbox(scope, words, mac.link, { mac.uploads }, preparer, pictureFiles)

    /** The pictures and files on their way to its panes. */
    val outbox: Outbox get() = if (sampling) samples.outbox else macOutbox

    /** The pictures in the terminals that were read. */
    val shots = ShotMemory()

    /** Shared by another app, until the user has said to which pane they go. */
    val shared = MutableStateFlow<List<Incoming>>(emptyList())

    val asks = WaitingAsks({ agents }, link.sampleWorkspace, scope)
    val wraps = WrapStore(app)
    val voices: VoiceLanguages = PhoneVoiceLanguages(app)
    val voice = Voice(Dictation(AndroidRecognisers(app), scope, SystemClock::elapsedRealtime)) {
        spokenLanguage(settings.settings.value.voiceLanguage)
    }
    val notices = NoticeBoard(app, link, asks, settings) { pane, text, unsure, run ->
        outbox.agent(pane).keep(text, run, if (unsure) app.getString(R.string.agent_answer_may_be_there) else null)
    }
    val service = LinkServiceControl(app, link, scope)

    /** A text that should be a pairing link, scanned, pasted, shared or opened, until the user has decided on it. */
    val pairLink = MutableStateFlow<String?>(null)

    private val _hints = Channel<String>(Channel.CONFLATED)

    /** What the user is to do on the page they were just led to. */
    val hints: Flow<String> = _hints.receiveAsFlow()

    fun hint(sentence: String) {
        _hints.trySend(sentence)
    }

    /** What is being started in a tab of its own, from the page of an agent or from the tabs. */
    val newSessions = NewSessions(scope, words, link, { agents }, { tabs }, first = { pane, text -> outbox.agent(pane).begins(text) }, say = ::hint)

    init {
        val started = System.currentTimeMillis()
        scope.launch(Dispatchers.IO) {
            pictureFiles.leftOver(started)
            pictureFiles.clean()
        }
    }

    /** Shows sample content in place of the Mac, until the app is started again. */
    fun useSample(sample: Boolean) {
        if (BuildConfig.SAMPLES) link.sample.value = if (sample) FakeLink(scope) else null
    }
}

/** As the user calls the phone, so that they know it in the list on the Mac. */
private fun phoneName(app: Application): String =
    Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL
