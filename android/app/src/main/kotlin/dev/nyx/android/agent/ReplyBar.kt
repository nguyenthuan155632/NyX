package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.ask.aboveSystem
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType

/**
 * Where the person types to the agent. [onAnswers] is there while the agent asks something and the person chose
 * to write instead: it leads back to the answers. With [focus] the keyboard comes up by itself.
 */
@Composable
fun ReplyBar(
    text: String,
    onChange: (String) -> Unit,
    hint: String,
    enabled: Boolean,
    line: Boolean,
    focus: Boolean,
    bottom: Dp,
    onSpeak: () -> Unit,
    onSend: () -> Unit,
    onAnswers: (() -> Unit)?,
) {
    val colors = Nyx.colors
    val ready = enabled && text.isNotBlank()
    Column(
        Modifier.fillMaxWidth().background(colors.background).aboveSystem(bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (line) Divider()
        if (onAnswers != null) NyxButton("Back to the answers", onAnswers, Modifier.padding(top = 4.dp), ButtonLook.Text, ButtonSize.Small)
        Row(
            Modifier
                // As wide as the conversation above, which has the same margins.
                .widthIn(max = ReadingWidth + 32.dp)
                .padding(start = 16.dp, end = 16.dp, top = if (onAnswers == null) 10.dp else 0.dp, bottom = 6.dp)
                .alpha(if (enabled) 1f else 0.5f),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            Field(text, onChange, hint, enabled, focus, onSpeak, onSend, Modifier.weight(1f))
            Box(
                Modifier
                    .size(52.dp)
                    .clip(CircleShape)
                    .background(if (ready) colors.accent else colors.sunken)
                    .clickable(enabled = ready, role = Role.Button, onClick = onSend)
                    .semantics { contentDescription = "Send" },
                contentAlignment = Alignment.Center,
            ) { GlyphIcon(Glyphs.Send, 23.dp, if (ready) colors.onAccent else colors.muted) }
        }
    }
}

@Composable
private fun Field(
    text: String,
    onChange: (String) -> Unit,
    hint: String,
    enabled: Boolean,
    focus: Boolean,
    onSpeak: () -> Unit,
    onSend: () -> Unit,
    modifier: Modifier,
) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(26.dp)
    val requester = remember { FocusRequester() }
    if (focus) LaunchedEffect(Unit) { requester.requestFocus() }
    Row(
        modifier.clip(shape).background(colors.card).border(1.dp, colors.line, shape).padding(start = 19.dp, end = 4.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        BasicTextField(
            value = text,
            onValueChange = onChange,
            modifier = Modifier.weight(1f).focusRequester(requester).semantics { contentDescription = "Reply" },
            enabled = enabled,
            textStyle = NyxType.note.copy(color = colors.ink),
            maxLines = 5,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Send,
            ),
            keyboardActions = KeyboardActions(onSend = { if (text.isNotBlank()) onSend() }),
            cursorBrush = SolidColor(colors.accent),
            decorationBox = { field ->
                Box(
                    Modifier.heightIn(min = 52.dp).padding(vertical = 10.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (text.isEmpty()) Text(hint, style = NyxType.note, color = colors.muted, maxLines = 1)
                    field()
                }
            },
        )
        Box(
            Modifier
                .padding(vertical = 4.dp)
                .size(44.dp)
                .clip(CircleShape)
                .clickable(enabled = enabled, role = Role.Button, onClick = onSpeak)
                .semantics { contentDescription = "Speak" },
            contentAlignment = Alignment.Center,
        ) { GlyphIcon(Glyphs.Microphone, 23.dp, colors.muted) }
    }
}
