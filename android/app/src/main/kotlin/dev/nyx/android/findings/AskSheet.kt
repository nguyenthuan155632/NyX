package dev.nyx.android.findings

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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.RoundButton
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.OptionRow
import dev.nyx.android.diff.PanelSheet
import dev.nyx.android.diff.SpeakButton
import dev.nyx.android.diff.joined
import dev.nyx.android.link.AgentTarget

/** Chooses who repairs a finding, or who reviews, and shows what they are sent. */
@Composable
fun AskSheet(
    asked: FindingsModel.Asking,
    online: Boolean,
    onSend: (agent: AgentTarget, note: String) -> Unit,
    onDismiss: () -> Unit,
) {
    var chosen by rememberSaveable { mutableIntStateOf(0) }
    var note by rememberSaveable { mutableStateOf("") }
    var reading by rememberSaveable { mutableStateOf(false) }
    val agent = asked.agents.getOrNull(chosen)

    PanelSheet(if (asked.finding == null) "Who should review?" else "Who should repair it?", onDismiss) { close ->
        fun send() {
            if (agent != null && online) close { onSend(agent, note) }
        }

        asked.agents.forEachIndexed { index, it ->
            OptionRow(it.name, it.note, selected = index == chosen, onSelect = { chosen = index })
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            NoteField(note, { note = it }, Modifier.weight(1f))
            val ready = agent != null && online && note.isNotBlank()
            RoundButton(
                Glyphs.Send,
                "Send",
                ::send,
                size = 52.dp,
                fill = if (ready) Nyx.colors.accent else Nyx.colors.sunken,
                color = if (ready) Nyx.colors.onAccent else Nyx.colors.muted,
                enabled = ready,
            )
        }
        asked.text?.let { text ->
            QuietButton(if (reading) "Hide the request" else "See the request", { reading = !reading })
            if (reading) Request(text, note)
        }
        NyxButton(
            if (agent?.pane == null) "Send to a new agent" else "Send to ${agent.name}",
            ::send,
            Modifier.fillMaxWidth(),
            size = ButtonSize.Main,
            enabled = agent != null && online,
        )
    }
}

/** Word for word what the agent gets. */
@Composable
private fun Request(text: String, note: String) {
    val whole = if (note.isBlank()) text else "$text\n\n${note.trim()}"
    Box(
        Modifier
            .fillMaxWidth()
            .background(Nyx.colors.sunken, RoundedCornerShape(12.dp))
            .padding(horizontal = 14.dp, vertical = 10.dp),
    ) { Text(whole, style = DiffType.printed) }
}

@Composable
private fun NoteField(note: String, onNote: (String) -> Unit, modifier: Modifier) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(26.dp)
    BasicTextField(
        note,
        onNote,
        modifier.semantics { contentDescription = "Note" },
        textStyle = NyxType.note.copy(color = colors.ink),
        maxLines = 4,
        cursorBrush = SolidColor(colors.accent),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    ) { field ->
        Row(
            Modifier
                .heightIn(min = 52.dp)
                .background(colors.card, shape)
                .border(1.dp, colors.line, shape)
                .padding(start = 20.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f).padding(vertical = 12.dp), contentAlignment = Alignment.CenterStart) {
                if (note.isEmpty()) Text("Add a note, if you like", style = NyxType.note, color = colors.muted)
                field()
            }
            SpeakButton({ onNote(joined(note, it)) }, color = colors.muted)
        }
    }
}
