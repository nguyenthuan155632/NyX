package dev.nyx.android.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue

/** What stands in a field, with its caret, and what takes the next that is typed there. */
internal class Written(val shown: TextFieldValue, val onChange: (TextFieldValue) -> Unit)

/** Behind a text that did not come from the keyboard, as one that was spoken or came back, one can go on typing. */
@Composable
internal fun rememberWritten(value: String, onChange: (String) -> Unit): Written {
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    val shown = if (field.text == value) field else TextFieldValue(value, TextRange(value.length))
    SideEffect { field = shown }
    return Written(shown) {
        val changed = it.text != field.text
        field = it
        if (changed) onChange(it.text)
    }
}
