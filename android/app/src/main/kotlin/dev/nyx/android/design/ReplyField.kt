package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** The caret stands before the hint, and not on its first letter. */
internal val CaretRoom = 4.dp

private val ReplyShape = RoundedCornerShape(28.dp)

/** The words of a [ReplyField] that a screen reader says. */
class ReplyLabels(val field: String, val speak: String, val send: String)

/** What the button to send does in its place, with the keyboard still there. [label] is for a screen reader. */
class Instead(val label: String, val onClick: () -> Unit)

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
    /** Null when nothing around the field has to know of it. */
    typing: Typing? = null,
    instead: Instead? = null,
    /** It lies over what scrolls below it. */
    floats: Boolean = false,
    /** Each a [LeadingButton]. The text begins further from the last than they are from one another. */
    start: (@Composable (Modifier) -> Unit)? = null,
    /** What goes with the text, over it. */
    above: (@Composable () -> Unit)? = null,
) {
    val own = if (typing == null) rememberTyping() else null
    val at = typing ?: own!!
    val colors = Nyx.colors
    val ready = enabled && canSend
    fun send() {
        if (!ready) return
        if (instead != null) return instead.onClick()
        at.putAway()
        onSend()
    }
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    // Behind a text that did not come from the keyboard one can go on typing.
    val shown = if (field.text == value) field else TextFieldValue(value, TextRange(value.length))
    SideEffect { field = shown }
    Column(
        modifier
            .then(if (own != null) Modifier.restsHere(own) else Modifier)
            .then(if (floats) Modifier.shadow(10.dp, ReplyShape, ambientColor = colors.scrim, spotColor = colors.scrim) else Modifier)
            .background(colors.card, ReplyShape)
            .border(1.dp, colors.line, ReplyShape)
            .heightIn(min = 56.dp)
            .padding(start = if (start == null) 20.dp else 4.dp, end = 4.dp),
    ) {
        if (above != null) Box(Modifier.padding(start = if (start == null) 0.dp else 10.dp, end = 10.dp, top = 14.dp)) { above() }
        Row(verticalAlignment = Alignment.Bottom) {
            val inside = Modifier.padding(vertical = 4.dp)
            if (start != null) {
                Row { start(inside) }
            }
            BasicTextField(
                value = shown,
                onValueChange = {
                    val changed = it.text != field.text
                    field = it
                    if (changed) onChange(it.text)
                },
                modifier = Modifier
                    .weight(1f)
                    .align(Alignment.CenterVertically)
                    .typedInto(at, enabled)
                    .semantics { contentDescription = labels.field },
                enabled = enabled,
                textStyle = NyxType.body.copy(color = colors.ink),
                maxLines = 6,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { send() }),
                cursorBrush = SolidColor(colors.accent),
                decorationBox = { inner ->
                    Box(Modifier.padding(vertical = 14.dp)) {
                        if (value.isEmpty()) {
                            Text(placeholder, Modifier.padding(start = CaretRoom), style = NyxType.body, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        inner()
                    }
                },
            )
            if (onSpeak != null) {
                RoundButton(Glyphs.Microphone, labels.speak, { at.putAway(); onSpeak() }, inside, color = colors.muted, enabled = enabled)
            }
            RoundButton(
                if (instead == null) Glyphs.Send else Glyphs.Yes,
                instead?.label ?: labels.send,
                ::send,
                inside,
                fill = if (ready) colors.accent else colors.sunken,
                color = if (ready) colors.onAccent else colors.muted,
                enabled = ready,
            )
        }
    }
}
