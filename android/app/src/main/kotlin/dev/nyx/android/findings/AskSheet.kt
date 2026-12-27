package dev.nyx.android.findings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.OptionRow
import dev.nyx.android.diff.joined
import dev.nyx.android.diff.rememberSpeech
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

    NyxSheet(onDismiss, if (asked.finding == null) "Who should review?" else "Who should repair it?") { close ->
        fun send() {
            if (agent != null && online) close { onSend(agent, note) }
        }

        asked.agents.forEachIndexed { index, it ->
            OptionRow(it.name, it.note, selected = index == chosen, onSelect = { chosen = index })
        }
        ReplyField(
            note,
            { note = it },
            "Add a note, if you like",
            ReplyLabels("Note", "Speak", "Send"),
            ::send,
            onSpeak = rememberSpeech { note = joined(note, it) },
            canSend = agent != null && online && note.isNotBlank(),
        )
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
