package dev.nyx.android.agent

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.agent.ask.aboveSystem
import dev.nyx.android.agent.commands.CommandOffer
import dev.nyx.android.attach.AttachField
import dev.nyx.android.attach.AttachNote
import dev.nyx.android.attach.AttachedRow
import dev.nyx.android.attach.NoteActions
import dev.nyx.android.attach.Outgoing
import dev.nyx.android.attach.TakesPictures
import dev.nyx.android.attach.noteOf
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Instead
import dev.nyx.android.design.Leading
import dev.nyx.android.design.LeadingButton
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.design.Space
import dev.nyx.android.design.Typing
import dev.nyx.android.link.MOST_PICTURES

/**
 * Where the person types to the agent. [onAnswers] is there while the agent asks something and the person chose
 * to write instead: it leads back to the answers. The keyboard comes up only
 * with a tap in the field.
 */
@Composable
fun ReplyBar(
    text: String,
    onChange: (String) -> Unit,
    hint: String,
    enabled: Boolean,
    typing: Typing,
    bottom: Dp,
    onSpeak: () -> Unit,
    onSend: () -> Unit,
    onAnswers: (() -> Unit)?,
    attach: AttachField? = null,
    noteActions: NoteActions? = null,
    offer: CommandOffer? = null,
    /** Between the conversation and the field. */
    over: (@Composable (Modifier) -> Unit)? = null,
) {
    val pictures = attach?.outgoing?.pictures?.all?.collectAsStateWithLifecycle()?.value.orEmpty()
    val stage = attach?.outgoing?.stage ?: Outgoing.Stage.Writing
    val note = attach?.outgoing?.let { noteOf(it.stage, it.problem, pictures, it.tooMany, it.left, it.gone) }
    // What the Mac is just giving to the agent does not change any more.
    val handing = stage == Outgoing.Stage.Handing
    val canAdd = enabled && !handing && pictures.size < MOST_PICTURES
    Column(
        Modifier.fillMaxWidth().fadesUp(Nyx.colors.background).aboveSystem(bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (onAnswers != null) NyxButton(stringResource(R.string.agent_back_to_answers), onAnswers, Modifier.padding(top = 4.dp), ButtonLook.Text, ButtonSize.Small)
        val first = if (onAnswers == null) Space.s16 else 0.dp
        val side = Modifier.widthIn(max = ReadingWidth + 24.dp).padding(horizontal = Space.s12)
        over?.invoke(side.padding(top = first, bottom = Space.s8))
        val top = if (over == null) first else 0.dp
        if (note != null && noteActions != null) AttachNote(note, noteActions, side.padding(top = top, bottom = Space.s8))
        TakesPictures(attach?.takeIf { it.takes && enabled }?.onPicture) {
            ReplyField(
                text,
                onChange,
                hint,
                ReplyLabels(stringResource(R.string.agent_reply), stringResource(R.string.speak), stringResource(R.string.main_answer_send)),
                onSend,
                Modifier
                    // A little wider than the words of the conversation.
                    .widthIn(max = ReadingWidth + 24.dp)
                    .padding(start = Space.s12, end = Space.s12, top = if (note == null) top else 0.dp, bottom = Space.s12)
                    .alpha(if (enabled) 1f else 0.5f),
                onSpeak,
                enabled && !handing,
                canSend = offer?.holdsBack != true && stage == Outgoing.Stage.Writing && (text.isNotBlank() || pictures.isNotEmpty()),
                typing = typing,
                // A part of a name is never sent: the agent would run what it takes it for.
                instead = offer?.next?.let { Instead(stringResource(R.string.agent_command_take_this, it.name)) { offer.take(it) } },
                floats = enabled,
                start = if (attach?.takes == true || offer?.hasButton == true) {
                    { inside ->
                        if (attach?.takes == true) {
                            LeadingButton(
                                Glyphs.Plus,
                                stringResource(R.string.attach_add),
                                { typing.putAway(); attach.choose() },
                                inside.alpha(if (canAdd || !enabled) 1f else 0.4f),
                                if (offer?.hasButton == true) Leading.First else Leading.Alone,
                                enabled = canAdd,
                            )
                        }
                        if (offer?.hasButton == true) {
                            LeadingButton(
                                Glyphs.Slash,
                                stringResource(R.string.agent_commands),
                                { offer.begin(); typing.begin() },
                                inside,
                                if (attach?.takes == true) Leading.Second else Leading.Alone,
                                enabled = enabled && !handing,
                            )
                        }
                    }
                } else {
                    null
                },
                above = if (pictures.isNotEmpty() && attach != null) ({ AttachedRow(pictures, !handing, attach.outgoing::remove) }) else null,
            )
        }
    }
}

/**
 * What scrolls below fades into [ground] before it reaches what stands here, and nothing of it is seen from there on:
 * neither beside the field nor between it and the keyboard, however high that is.
 */
internal fun Modifier.fadesUp(ground: Color) = drawWithCache {
    val end = 28.dp.toPx()
    val fade = Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.6f to ground.copy(alpha = 0.9f), 1f to ground, endY = end)
    onDrawBehind { drawRect(fade) }
}
