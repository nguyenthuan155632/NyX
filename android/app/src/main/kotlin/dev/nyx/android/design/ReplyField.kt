package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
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
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private val ReplyShape = RoundedCornerShape(28.dp)

/** The words of a [ReplyField] that a screen reader says. */
class ReplyLabels(val field: String, val speak: String, val send: String)

/** A line to an agent, typed or spoken. Sending it puts the keyboard away. The button to send fills with the accent once there is something to send. */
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
    typing: Typing = rememberTyping(),
    /** It lies over what scrolls below it. */
    floats: Boolean = false,
) {
    val colors = Nyx.colors
    val ready = enabled && canSend
    fun send() {
        if (!ready) return
        typing.putAway()
        onSend()
    }
    Row(
        modifier
            .then(if (floats) Modifier.shadow(10.dp, ReplyShape, ambientColor = colors.scrim, spotColor = colors.scrim) else Modifier)
            .background(colors.card, ReplyShape)
            .border(1.dp, colors.line, ReplyShape)
            .heightIn(min = 56.dp)
            .padding(start = 20.dp, end = 4.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        BasicTextField(
            value = value,
            onValueChange = onChange,
            modifier = Modifier
                .weight(1f)
                .align(Alignment.CenterVertically)
                .typedInto(typing)
                .semantics { contentDescription = labels.field },
            enabled = enabled,
            textStyle = NyxType.body.copy(color = colors.ink),
            maxLines = 6,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { send() }),
            cursorBrush = SolidColor(colors.accent),
            decorationBox = { field ->
                Box(Modifier.padding(vertical = 14.dp)) {
                    if (value.isEmpty()) {
                        Text(placeholder, style = NyxType.body, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    field()
                }
            },
        )
        val inside = Modifier.padding(vertical = 4.dp)
        if (onSpeak != null) {
            RoundButton(Glyphs.Microphone, labels.speak, { typing.putAway(); onSpeak() }, inside, color = colors.muted, enabled = enabled)
        }
        RoundButton(
            Glyphs.Send,
            labels.send,
            ::send,
            inside,
            fill = if (ready) colors.accent else colors.sunken,
            color = if (ready) colors.onAccent else colors.muted,
            enabled = ready,
        )
    }
}
