package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.words.WaitingPane

/** Answers an agent without opening its terminal. */
@Composable
fun AnswerSheet(waiting: WaitingPane, onSend: (String) -> Unit, onDismiss: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    NyxSheet(onDismiss) { close ->
        fun send(answer: String) {
            if (answer.isNotBlank()) close { onSend(answer.trim()) }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphIcon(Glyphs.Waiting, 18.dp, Nyx.colors.accent, onTop = Nyx.colors.onAccent)
            Text(waiting.title, style = NyxType.label, color = Nyx.colors.muted)
        }
        Text(waiting.question, Modifier.semantics { heading() }, style = NyxType.question)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            for (reply in listOf("Yes", "No")) {
                NyxButton(reply, { send(reply) }, Modifier.weight(1f), ButtonLook.Tinted)
            }
        }
        NyxField(
            value = text,
            onChange = { text = it },
            label = "Your answer",
            placeholder = "Or type an answer",
            options = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Send,
            ),
            actions = KeyboardActions(onSend = { send(text) }),
        )
        NyxButton("Send", { send(text) }, Modifier.fillMaxWidth(), enabled = text.isNotBlank())
    }
}
