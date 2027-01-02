package dev.nyx.android.link.real

import android.app.Application
import dev.nyx.android.BuildConfig
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.UsageLink
import dev.nyx.android.words.ResourceWords
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** The NyX on the user's Mac, and the ways to what is in it. */
class RealMac internal constructor(rust: RustLink, core: Core, taps: TapStore) {
    val link: NyxLink = rust
    val tabs: TabsLink = RustTabsLink(rust.wire)
    val terminals: TerminalLink = RustTerminalLink(rust.wire)
    val agents: AgentLink = RustAgentLink(rust.wire)
    val git: GitLink = RustGitLink(rust.wire)
    val findings: FindingsLink = RustFindingsLink(rust.wire)
    val look: LookLink = RustLookLink(rust.wire)
    val uploads: UploadLink = RustUploadLink(rust.wire)
    val usage: UsageLink = RustUsageLink(rust.wire)
    val council: CouncilLink = RustCouncilLink(rust.wire, core, taps)
}

/** [phoneName] is what the Mac lists this phone as. */
fun realMac(app: Application, phoneName: String, appVersion: String): RealMac {
    val core = NativeCore()
    val link = RustLink(
        core = core,
        store = StoredPairing(app),
        network = SystemNetwork(app),
        wakes = wakes(app),
        phone = Phone(phoneName, appVersion),
        words = ResourceWords(app.resources),
        rules = DialRules(local = BuildConfig.DEBUG),
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Default.limitedParallelism(1)),
        inFront = inFront(app),
    )
    return RealMac(link, core, StoredTaps(app))
}
