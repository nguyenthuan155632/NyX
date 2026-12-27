package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.attach.Attaching
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.fake.FakePictures
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.main.MainFrame
import kotlinx.coroutines.flow.MutableStateFlow

/** The pictures show it in the time zone of the machine, so not as the 14:32 of the design. */
const val SINCE = 1_800_000_000L

fun view(
    status: AgentStatus,
    items: List<AgentItem> = SampleConversation.edits,
    ask: AgentAsk? = null,
    name: String = "claude",
    unsent: Unsent? = null,
    info: AgentInfo? = null,
) = AgentView(name, "api-server", "~/code/api-server", status, items, ask, unsent, now = SINCE, info = info)

/** Draws the pictures of the sample at once. */
object DrawnPictures : Pictures {
    override fun kept(shot: Shot) = FakePictures.draw(shot.ref, 1024).asImageBitmap()
    override suspend fun load(shot: Shot, side: Int) = Loaded.Ready(kept(shot))
}

/** Hears what a test says. */
class ScriptedVoice(heard: String = "") : VoiceSource {
    override val language = "English (US)"
    override val needsMicrophone = false
    override val problem = MutableStateFlow<Int?>(null)
    override val listening = MutableStateFlow(false)
    override val transcript = MutableStateFlow(heard)
    override val level = MutableStateFlow(1f)

    override fun start() {
        listening.value = true
    }

    override fun stop() {
        listening.value = false
    }
}

/** Notes every call, in words. */
class Calls {
    val made = mutableListOf<String>()
    val actions = AgentActions(
        back = { made += "back" },
        openTerminal = { made += "terminal" },
        reply = { made += "reply $it" },
        approve = { made += "approve $it" },
        deny = { made += "deny $it" },
        choose = { ask, index -> made += "choose $ask $index" },
        detail = { made += "detail $it" },
        restart = { made += "restart" },
        retry = { made += "retry" },
    )
}

@Composable
fun Page(
    view: AgentView,
    voice: VoiceSource = ScriptedVoice(),
    calls: Calls = Calls(),
    pictures: Pictures = DrawnPictures,
    attaching: Attaching? = null,
    terminal: (@Composable () -> Unit)? = null,
) = MainFrame(null, 0, {}) { bottom -> AgentPage(view, voice, bottom, calls.actions, terminal = terminal, pictures = pictures, attaching = attaching) }

/** Stands where the terminal goes, which is not built here. */
@Composable
fun TerminalStandIn() = Box(Modifier.fillMaxSize().background(TerminalColors.Dark.background).padding(14.dp, 12.dp)) {
    Text("> the terminal", style = NyxType.diff, color = TerminalColors.Dark.foreground)
}
