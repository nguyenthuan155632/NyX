package dev.nyx.android.agent

import android.app.Application
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.attach.Attaching
import dev.nyx.android.attach.Attachments
import dev.nyx.android.attach.Outbox
import dev.nyx.android.attach.Outgoing
import dev.nyx.android.attach.PictureFiles
import dev.nyx.android.attach.Preparer
import dev.nyx.android.attach.ScriptedUploads
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakePictures
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.main.MainFrame
import dev.nyx.android.settings.PictureSize
import dev.nyx.android.voice.LocalVoice
import dev.nyx.android.voice.ScriptedSpeech
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.flowOf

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

/** Notes every call, in words. */
class Calls {
    val made = mutableListOf<String>()

    /** What waits to hear what became of a reply. */
    var sent: Sent? = null
    val actions = AgentActions(
        back = { made += "back" },
        openTerminal = { made += "terminal" },
        reply = { text, hears -> made += "reply $text"; sent = hears },
        approve = { made += "approve $it" },
        deny = { made += "deny $it" },
        choose = { ask, index -> made += "choose $ask $index" },
        detail = { made += "detail $it" },
        restart = { made += "restart" },
        retry = { made += "retry" },
        replyForMenu = { text, leaves, hears -> made += "reply $text, then ${if (leaves) "to the terminal" else "stay"}"; sent = hears },
        openSub = { made += "open ${it.id}" },
        look = { made += "look" },
    )
}

@Composable
fun Page(
    view: AgentView,
    speech: ScriptedSpeech = ScriptedSpeech(),
    calls: Calls = Calls(),
    pictures: Pictures = DrawnPictures,
    attaching: Attaching? = null,
    commands: CommandBook? = null,
    newSession: NewSession? = null,
    terminal: (@Composable () -> Unit)? = null,
) = CompositionLocalProvider(LocalVoice provides speech.voice()) {
    MainFrame(null, 0, {}) { bottom -> AgentPage(view, bottom, calls.actions, terminal = terminal, pictures = pictures, attaching = attaching, commands = commands, newSession = newSession) }
}

/** Stands where the terminal goes, which is not built here. */
@Composable
fun TerminalStandIn() = Box(Modifier.fillMaxSize().background(TerminalColors.Dark.background).padding(14.dp, 12.dp)) {
    Text("> the terminal", style = NyxType.diff, color = TerminalColors.Dark.foreground)
}

/** The way of what is sent, which [uploads] takes. */
fun attaching(uploads: ScriptedUploads = ScriptedUploads(), takes: Boolean = true): Attaching {
    val app = ApplicationProvider.getApplicationContext<Application>()
    val scope = CoroutineScope(Dispatchers.Main.immediate)
    val files = PictureFiles(app)
    val outgoing = Outgoing(11, scope, phoneWords(), Attachments(scope, phoneWords(), { uploads }, flowOf(true)), { uploads }, flowOf(false))
    return Attaching(outgoing, Outbox(scope, phoneWords(), FakeLink(scope), { uploads }, Preparer(app, files, { PictureSize.Large }), files), takes)
}
