package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.markdown.MarkdownText
import dev.nyx.android.agent.markdown.OneBlock
import dev.nyx.android.agent.pictures.PictureRow
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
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
internal fun Said(entry: Entry.Said, pictures: Pictures, online: Boolean, onPicture: (Shot) -> Unit, onPointed: (at: Int) -> Unit, onHold: () -> Unit) =
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
        Column(Modifier.fillMaxWidth(0.85f), Arrangement.spacedBy(Space.s8), Alignment.End) {
            if (entry.shots.isNotEmpty()) PictureRow(entry.shots, pictures, online, onPicture)
            if (entry.words.isNotBlank()) Bubble(entry.words, onHold)
            entry.prompt.files.forEach { FileChip(it) }
            entry.pointed.forEachIndexed { at, target -> PointedChip(target) { onPointed(at) } }
        }
    }

@Composable
private fun Bubble(text: String, onHold: () -> Unit) {
    var whole by rememberSaveable { mutableStateOf(false) }
    var long by remember(text) { mutableStateOf(false) }
    Column(Modifier.background(Nyx.colors.said, BubbleShape).padding(horizontal = Space.s16, vertical = 10.dp)) {
        Text(
            remember(text) { plainSymbols(text) },
            Modifier.held({ text }, onHold),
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

/** What can be done with a message. */
@Composable
internal fun MessageSheet(text: String, isMarkdown: Boolean, onDismiss: () -> Unit) {
    var selecting by rememberSaveable { mutableStateOf(false) }
    val copy = rememberCopy()
    NyxSheet(onDismiss, title = if (selecting) stringResource(R.string.agent_select) else null) { close ->
        if (selecting) {
            SelectionContainer { if (isMarkdown) MarkdownText(text, exact = true) else Text(text, style = NyxType.lead) }
        } else {
            Column {
                ListRow(stringResource(R.string.agent_copy), glyph = Glyphs.Copy, onClick = {
                    copy(text)
                    close {}
                })
                ListRow(stringResource(R.string.agent_select), glyph = Glyphs.Select, onClick = { selecting = true })
            }
        }
    }
}
