package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.QuietButton
import dev.nyx.android.link.AgentStatus

/** Above the conversation while the link is down. */
@Composable
fun OfflineBanner(onRetry: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .padding(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 10.dp)
        .background(Nyx.colors.badSoft, RoundedCornerShape(16.dp))
        .padding(start = 14.dp, end = 12.dp, top = 6.dp, bottom = 6.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val bad = Nyx.colors.bad
    GlyphIcon(Glyphs.Offline, 21.dp, bad)
    Text("Mac offline. Answers can’t be sent now.", Modifier.weight(1f), style = AgentType.banner)
    QuietButton("Retry", onRetry, color = bad)
}

/** The shape of a conversation while it is being read. */
@Composable
fun ReadingSkeleton(modifier: Modifier = Modifier) = Column(
    modifier
        .fillMaxSize()
        .semantics { contentDescription = "Reading the conversation" }
        .padding(horizontal = 16.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    val color = Nyx.colors.sunken
    Box(Modifier.align(Alignment.End).size(230.dp, 64.dp).background(color, RoundedCornerShape(20.dp)))
    for (part in listOf(0.94f, 0.88f, 0.4f, CARD, CARD, CARD, 0.9f, 0.62f)) {
        val card = part == CARD
        Box(
            Modifier
                .fillMaxWidth(if (card) 1f else part)
                .height(if (card) 46.dp else 14.dp)
                .background(color, RoundedCornerShape(if (card) 14.dp else 7.dp)),
        )
    }
}

private const val CARD = -1f

@Composable
fun NothingAsked(agent: String, folder: String?, modifier: Modifier = Modifier) =
    Centred(Glyphs.Chat, "Nothing here yet", emptyNote(agent, folder), modifier)

/** The conversation can't be shown, but the terminal can. */
@Composable
fun NoConversation(agent: String, onTerminal: () -> Unit, modifier: Modifier = Modifier) = Centred(
    Glyphs.Prompt,
    "Can’t read this conversation",
    "The terminal shows everything $agent says, and takes your answers too.",
    modifier,
) {
    NyxButton("See terminal", onTerminal, Modifier.padding(top = 6.dp))
}

@Composable
private fun Centred(
    glyph: Glyph,
    title: String,
    note: String,
    modifier: Modifier,
    action: @Composable () -> Unit = {},
) = Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    Column(
        Modifier
            .widthIn(max = 480.dp)
            .verticalScroll(rememberScrollState())
            .padding(start = 32.dp, end = 32.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.padding(bottom = 6.dp).size(76.dp).background(Nyx.colors.tint, RoundedCornerShape(28.dp)),
            contentAlignment = Alignment.Center,
        ) { GlyphIcon(glyph, 34.dp, Nyx.colors.onTint) }
        Text(title, Modifier.semantics { heading() }, style = AgentType.empty, textAlign = TextAlign.Center)
        Text(note, style = AgentType.emptyNote, color = Nyx.colors.muted, textAlign = TextAlign.Center)
        action()
    }
}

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
            Text("$agent stopped by itself", Modifier.semantics { heading() }, style = AgentType.sectionTitle)
        }
        stopped.reason?.let { Text(it, style = AgentType.activity, color = colors.muted) }
        Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val each = Modifier.weight(1f).fillMaxHeight()
            NyxButton("See terminal", onTerminal, each, ButtonLook.Outlined, ButtonSize.Small, inset = 8.dp)
            NyxButton("Start again", onRestart, each, size = ButtonSize.Small, inset = 8.dp)
        }
    }
}
