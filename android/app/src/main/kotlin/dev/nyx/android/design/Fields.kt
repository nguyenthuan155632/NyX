package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** A text field. On a sheet, which has the colour of a card, [fill] it with the background instead. */
@Composable
fun NyxField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    placeholder: String,
    modifier: Modifier = Modifier,
    style: TextStyle = NyxType.message,
    singleLine: Boolean = true,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE,
    height: Dp = 60.dp,
    enabled: Boolean = true,
    options: KeyboardOptions = KeyboardOptions.Default,
    actions: KeyboardActions = KeyboardActions.Default,
    fill: Color = Nyx.colors.card,
) {
    val colors = Nyx.colors
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    val written = rememberWritten(value, onChange)
    BasicTextField(
        value = written.shown,
        onValueChange = written.onChange,
        modifier = modifier.fillMaxWidth().semantics { contentDescription = label },
        textStyle = style.copy(color = colors.ink),
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        enabled = enabled,
        keyboardOptions = options,
        keyboardActions = actions,
        interactionSource = interactions,
        cursorBrush = SolidColor(colors.accent),
        decorationBox = { field ->
            Box(
                Modifier
                    .heightIn(min = height)
                    .background(fill, FieldShape)
                    .border(
                        if (focused) 2.dp else 1.dp,
                        if (focused) colors.accent else colors.line,
                        FieldShape,
                    )
                    .padding(horizontal = 18.dp, vertical = 14.dp),
                contentAlignment = if (minLines > 1) Alignment.TopStart else Alignment.CenterStart,
            ) {
                if (value.isEmpty()) Text(placeholder, Modifier.padding(start = CaretRoom), style = style, color = colors.muted, maxLines = maxLines)
                field()
            }
        },
    )
}
