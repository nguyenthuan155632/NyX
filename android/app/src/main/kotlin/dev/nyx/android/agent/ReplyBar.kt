package dev.nyx.android.agent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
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
import dev.nyx.android.design.Banner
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
import dev.nyx.android.design.Tone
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
    newSession: NewSession? = null,
    noteActions: NoteActions? = null,
    offer: CommandOffer? = null,
    /** Between the conversation and the field. */
    over: (@Composable (Modifier) -> Unit)? = null,
    /** Whether it is needed now. It fades, and the room it takes is there from its first moment to its last. */
    overShown: Boolean = true,
) {
    val every = attach?.outgoing?.pictures?.all?.collectAsStateWithLifecycle()?.value.orEmpty()
    // Those of a text that was sent stand with it in the conversation.
    val pictures = every.filterNot { attach?.outgoing?.isWithEcho(it.id) == true }
    val stage = attach?.outgoing?.stage ?: Outgoing.Stage.Writing
    val note = attach?.outgoing?.let { noteOf(it.stage, it.problem, every, it.tooMany, it.left, it.gone) }
    val hasAdd = attach != null && (attach.takes || newSession != null)
    val canAdd = enabled && (pictures.size < MOST_PICTURES || newSession != null)
    Column(
        Modifier.fillMaxWidth().fadesUp(Nyx.colors.background).aboveSystem(bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (onAnswers != null) NyxButton(stringResource(R.string.agent_back_to_answers), onAnswers, Modifier.padding(top = 4.dp), ButtonLook.Text, ButtonSize.Small)
        val first = if (onAnswers == null) Space.s16 else 0.dp
        val side = Modifier.widthIn(max = ReadingWidth + 24.dp).padding(horizontal = Space.s12)
        val there = remember { MutableTransitionState(over != null && overShown) }
        there.targetState = over != null && overShown
        var last by remember { mutableStateOf(over) }
        if (over != null) SideEffect { last = over }
        AnimatedVisibility(there, enter = fadeIn(tween(FADE_MS)), exit = fadeOut(tween(FADE_MS))) { (over ?: last)?.invoke(side.padding(top = first, bottom = Space.s8)) }
        val top = if (there.currentState || there.targetState) 0.dp else first
        val starting = newSession?.starting == true
        // One at a time. This one is over in some seconds.
        if (starting) {
            Banner(stringResource(R.string.new_session_starting), Glyphs.Clock, Tone.Accent, side.padding(top = top, bottom = Space.s8))
        } else if (note != null && noteActions != null) {
            AttachNote(note, noteActions, side.padding(top = top, bottom = Space.s8))
        }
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
                    .padding(start = Space.s12, end = Space.s12, top = if (note == null && !starting) top else 0.dp, bottom = Space.s12)
                    .alpha(if (enabled) 1f else 0.5f),
                onSpeak,
                enabled,
                canSend = offer?.holdsBack != true && stage == Outgoing.Stage.Writing && (text.isNotBlank() || pictures.isNotEmpty()),
                typing = typing,
                // A part of a name is never sent: the agent would run what it takes it for.
                instead = offer?.next?.let { Instead(stringResource(R.string.agent_command_take_this, it.name)) { offer.take(it) } },
                floats = enabled,
                start = if (hasAdd || offer?.hasButton == true) {
                    { inside ->
                        if (hasAdd) {
                            LeadingButton(
                                Glyphs.Plus,
                                stringResource(if (newSession == null) R.string.attach_add else R.string.attach_title_more),
                                { typing.putAway(); attach?.choose() },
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
                                if (hasAdd) Leading.Second else Leading.Alone,
                                enabled = enabled,
                            )
                        }
                    }
                } else {
                    null
                },
                above = if (pictures.isNotEmpty() && attach != null) ({ AttachedRow(pictures, canRemove = true, attach.outgoing::remove) }) else null,
            )
        }
    }
}

private const val FADE_MS = 150

/**
 * What scrolls below fades into [ground] before it reaches what stands here, and nothing of it is seen from there on:
 * neither beside the field nor between it and the keyboard, however high that is.
 */
internal fun Modifier.fadesUp(ground: Color) = drawWithCache {
    val end = 28.dp.toPx()
    val fade = Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.6f to ground.copy(alpha = 0.9f), 1f to ground, endY = end)
    onDrawBehind { drawRect(fade) }
}
