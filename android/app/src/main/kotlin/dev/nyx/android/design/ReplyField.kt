package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp

private val ReplyShape = RoundedCornerShape(26.dp)

/** The words of a [ReplyField] that a screen reader says. */
class ReplyLabels(val field: String, val speak: String, val send: String)

/** A line to an agent, typed or spoken. The button to send fills with the accent once there is something to send. */
@Composable
fun ReplyField(
    value: String,
    onChange: (String) -> Unit,
    placeholder: String,
    labels: ReplyLabels,
    onSend: () -> Unit,
    modifier: Modifier = Modifier,
    onSpeak: (() -> Unit)? = null,
    enabled: Boolean = true,
    canSend: Boolean = value.isNotBlank(),
    focus: FocusRequester? = null,
) {
    val colors = Nyx.colors
    val ready = enabled && canSend
    Row(modifier, Arrangement.spacedBy(8.dp), Alignment.Bottom) {
        BasicTextField(
            value = value,
            onValueChange = onChange,
            modifier = Modifier.weight(1f).then(if (focus != null) Modifier.focusRequester(focus) else Modifier).semantics { contentDescription = labels.field },
            enabled = enabled,
            textStyle = NyxType.body.copy(color = colors.ink),
            maxLines = 5,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { if (ready) onSend() }),
            cursorBrush = SolidColor(colors.accent),
            decorationBox = { field ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 52.dp)
                        .background(colors.card, ReplyShape)
                        .border(1.dp, colors.line, ReplyShape)
                        .padding(start = 21.dp, end = 3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.weight(1f).padding(vertical = 13.dp)) {
                        if (value.isEmpty()) Text(placeholder, style = NyxType.body, color = colors.muted, maxLines = 1)
                        field()
                    }
                    if (onSpeak != null) {
                        RoundButton(
                            Glyphs.Microphone,
                            labels.speak,
                            onSpeak,
                            color = colors.muted,
                            enabled = enabled,
                        )
                    }
                }
            },
        )
        RoundButton(
            Glyphs.Send,
            labels.send,
            onSend,
            size = 52.dp,
            fill = if (ready) colors.accent else colors.sunken,
            color = if (ready) colors.onAccent else colors.muted,
            enabled = ready,
        )
    }
}
