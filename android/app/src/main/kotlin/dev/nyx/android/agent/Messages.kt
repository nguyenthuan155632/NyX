package dev.nyx.android.agent

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.markdown.MarkdownText
import dev.nyx.android.agent.markdown.OneBlock
import dev.nyx.android.agent.pictures.PictureRow
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.attach.Echo
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.Space
import dev.nyx.android.words.plainSymbols

private val BubbleShape = RoundedCornerShape(22.dp)

/** How much of a long prompt is shown at first. */
private const val FOLDED_LINES = 8

/** What the person said, at the right, with their pictures above it, and their files and what they pointed at below. */
@Composable
internal fun Said(
    entry: Entry.Said,
    pictures: Pictures,
    online: Boolean,
    /** Null once the conversation of the Mac has it. */
    echo: Echo.State?,
    onTakeBack: () -> Unit,
    onPicture: (Shot) -> Unit,
    onPointed: (at: Int) -> Unit,
    onHold: () -> Unit,
) {
    val underWay = echo == Echo.State.Waiting || echo == Echo.State.Sending || echo == Echo.State.First
    // Nothing is added below it, so nothing moves when it is there.
    val strength by animateFloatAsState(if (underWay) UNDER_WAY else 1f, label = "strength")
    val said = if (underWay) stringResource(R.string.agent_echo_sending) else null
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
        Column(
            Modifier.fillMaxWidth(0.85f).graphicsLayer { alpha = strength },
            Arrangement.spacedBy(Space.s8),
            Alignment.End,
        ) {
            if (entry.shots.isNotEmpty()) PictureRow(entry.shots, pictures, online, onPicture)
            if (entry.words.isNotBlank()) Bubble(entry.words, said, onHold)
            entry.prompt.files.forEach { FileChip(it) }
            entry.pointed.forEachIndexed { at, target -> PointedChip(target) { onPointed(at) } }
            if (entry.prompt.queued) Below(stringResource(R.string.agent_echo_queued))
            if (echo == Echo.State.First) Below(stringResource(R.string.agent_first_waits))
            if (echo is Echo.State.Unsure) if (echo.missed) Missed(echo.message, onTakeBack) else Unsure(echo.message, onTakeBack)
        }
    }
}

private const val UNDER_WAY = 0.55f

/** Why the agent has not read it yet. */
@Composable
private fun Below(why: String) = Row(horizontalArrangement = Arrangement.spacedBy(Space.s4), verticalAlignment = Alignment.CenterVertically) {
    GlyphIcon(Glyphs.Clock, 14.dp, Nyx.colors.muted)
    Text(why, style = NyxType.small, color = Nyx.colors.muted)
}

/** The agent never got it, which is nobody's fault. Only the person sends it again. */
@Composable
private fun Missed(why: String, onTakeBack: () -> Unit) = Column(horizontalAlignment = Alignment.End) {
    Text(why, style = NyxType.small, color = Nyx.colors.muted, textAlign = TextAlign.End)
    QuietButton(stringResource(R.string.agent_echo_take_back), onTakeBack)
}

/** Whether it arrived is not known here. Only the person sends it again, from the field. */
@Composable
private fun Unsure(why: String, onTakeBack: () -> Unit) = Column(horizontalAlignment = Alignment.End) {
    Row(horizontalArrangement = Arrangement.spacedBy(Space.s4), verticalAlignment = Alignment.CenterVertically) {
        GlyphIcon(Glyphs.Risk, 14.dp, Nyx.colors.bad)
        Text(stringResource(R.string.agent_echo_unsure), style = NyxType.smallMedium, color = Nyx.colors.bad)
    }
    Text(stringResource(R.string.attach_may_be_there, why), style = NyxType.small, color = Nyx.colors.muted, textAlign = TextAlign.End)
    QuietButton(stringResource(R.string.agent_echo_take_back), onTakeBack)
}

@Composable
private fun Bubble(text: String, state: String?, onHold: () -> Unit) {
    var whole by rememberSaveable { mutableStateOf(false) }
    var long by remember(text) { mutableStateOf(false) }
    Column(Modifier.background(Nyx.colors.said, BubbleShape).padding(horizontal = Space.s16, vertical = 10.dp)) {
        Text(
            remember(text) { plainSymbols(text) },
            Modifier.held({ text }, onHold).semantics { if (state != null) stateDescription = state },
            style = AgentType.reading,
            maxLines = if (whole) Int.MAX_VALUE else FOLDED_LINES,
            overflow = TextOverflow.Ellipsis,
            onTextLayout = { if (!whole) long = it.hasVisualOverflow },
        )
        if (long || whole) {
            QuietButton(stringResource(if (whole) R.string.agent_show_less else R.string.agent_show_more), { whole = !whole })
        }
    }
}

/** A block of what the agent said: no frame, the whole width. [answer] gives all that the message says. */
@Composable
internal fun Part(part: Line.Content.Part, answer: (id: String) -> String, onHold: (id: String) -> Unit) =
    Box(Modifier.fillMaxWidth().held({ answer(part.message) }) { onHold(part.message) }) { OneBlock(part.block) }

/** Holding it offers to copy it. A screen reader has the same among its actions. */
@Composable
private fun Modifier.held(text: () -> String, onHold: () -> Unit): Modifier {
    val touch = LocalHapticFeedback.current
    val hold by rememberUpdatedState(onHold)
    val whole by rememberUpdatedState(text)
    val copy = rememberCopy()
    val copyLabel = stringResource(R.string.agent_copy)
    val selectLabel = stringResource(R.string.agent_select)
    return pointerInput(Unit) {
        detectTapGestures(onLongPress = {
            touch.performHapticFeedback(HapticFeedbackType.LongPress)
            hold()
        })
    }.semantics {
        customActions = listOf(
            CustomAccessibilityAction(copyLabel) { copy(whole()); true },
            CustomAccessibilityAction(selectLabel) { hold(); true },
        )
    }
}

/** What can be done with a message. With a [title] it is one whose words are not in the conversation, and they come first. */
@Composable
internal fun MessageSheet(text: String, isMarkdown: Boolean, onDismiss: () -> Unit, title: String? = null) {
    var selecting by rememberSaveable { mutableStateOf(false) }
    val copy = rememberCopy()
    NyxSheet(onDismiss, title = title ?: if (selecting) stringResource(R.string.agent_select) else null) { close ->
        if (selecting || title != null) {
            SelectionContainer { if (isMarkdown) MarkdownText(text, exact = true) else Text(text, style = NyxType.lead) }
        }
        if (!selecting) {
            Column {
                ListRow(stringResource(R.string.agent_copy), glyph = Glyphs.Copy, onClick = {
                    copy(text)
                    close {}
                })
                if (title == null) ListRow(stringResource(R.string.agent_select), glyph = Glyphs.Select, onClick = { selecting = true })
            }
        }
    }
}
