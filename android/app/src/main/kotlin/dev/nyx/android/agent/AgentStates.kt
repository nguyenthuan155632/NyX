package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.design.described
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.words.rememberWords

/** Above the conversation while the link is down. */
@Composable
fun OfflineBanner(onRetry: () -> Unit) =
    Banner(stringResource(R.string.agent_offline), Glyphs.Offline, Tone.Problem, UnderBar, stringResource(R.string.retry), onRetry)

/** The agent waits, and there is nothing to answer here. */
@Composable
internal fun DialogBanner(onTerminal: (() -> Unit)?) =
    Banner(stringResource(R.string.dialog_open), Glyphs.Prompt, Tone.Accent, UnderBar, onTerminal?.let { stringResource(R.string.home_see_terminal) }, onTerminal ?: {})

/** The shape of a conversation while it is being read. */
@Composable
fun ReadingSkeleton(modifier: Modifier = Modifier) = Column(
    modifier
        .fillMaxSize()
        .described(stringResource(R.string.agent_reading))
        .padding(horizontal = 20.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    SkeletonBar(64.dp, Modifier.align(Alignment.End).width(230.dp), corner = 20.dp)
    for (part in listOf(0.94f, 0.88f, 0.4f, STEPS, 0.9f, 0.97f, 0.62f)) {
        val around = if (part == STEPS) Modifier.padding(vertical = 10.dp) else Modifier
        SkeletonBar(14.dp, around.fillMaxWidth(part))
    }
}

/** The line of the folded steps, with room around it. */
private const val STEPS = 0.5f

@Composable
fun NothingAsked(agent: String, folder: String?, modifier: Modifier = Modifier) =
    EmptyState(Glyphs.Chat, stringResource(R.string.agent_nothing), emptyNote(agent, folder, rememberWords()), modifier)

/** The conversation can't be shown, but the terminal can. */
@Composable
fun NoConversation(agent: String, onTerminal: () -> Unit, modifier: Modifier = Modifier) = EmptyState(
    Glyphs.Prompt,
    stringResource(R.string.agent_unreadable),
    stringResource(R.string.agent_unreadable_text, agent),
    modifier,
) {
    NyxButton(stringResource(R.string.home_see_terminal), onTerminal, Modifier.padding(top = 6.dp))
}

/** The end of a conversation whose pane was closed, here or on the Mac. */
@Composable
fun ClosedCard(agent: String) = Text(
    stringResource(R.string.agent_closed_text, agent),
    Modifier
        .fillMaxWidth()
        .background(Nyx.colors.card, CardShape)
        .border(1.dp, Nyx.colors.line, CardShape)
        .padding(horizontal = 19.dp, vertical = 17.dp),
    style = AgentType.activity,
    color = Nyx.colors.muted,
)

/** At the end of the conversation of an agent whose process ended. */
@Composable
fun StoppedCard(agent: String, stopped: AgentStatus.Stopped, onTerminal: () -> Unit, onRestart: () -> Unit) {
    val colors = Nyx.colors
    Column(
        Modifier
            .fillMaxWidth()
            .background(colors.card, CardShape)
            .border(1.dp, colors.line, CardShape)
            .padding(horizontal = 19.dp, vertical = 17.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphIcon(Glyphs.Cross, 19.dp, colors.bad)
            Text(stringResource(R.string.agent_stopped_itself, agent), Modifier.semantics { heading() }, style = AgentType.sectionTitle)
        }
        stopped.reason?.let { Text(it, style = AgentType.activity, color = colors.muted) }
        Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val each = Modifier.weight(1f).fillMaxHeight()
            NyxButton(stringResource(R.string.home_see_terminal), onTerminal, each, ButtonLook.Outlined, ButtonSize.Small, inset = 8.dp)
            NyxButton(stringResource(R.string.agent_start_again), onRestart, each, size = ButtonSize.Small, inset = 8.dp)
        }
    }
}
