package dev.nyx.android.findings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.OptionRow
import dev.nyx.android.diff.joined
import dev.nyx.android.link.AgentTarget
import dev.nyx.android.voice.VoiceSheet

/** Chooses who repairs a finding, or who reviews, and shows what they are sent. */
@Composable
fun AskSheet(
    asked: FindingsModel.Asking,
    online: Boolean,
    onSend: (agent: AgentTarget, note: String) -> Unit,
    onDismiss: () -> Unit,
) {
    // Not its place: the list changes while the sheet is open, and the request must not go to a neighbour.
    var chosen by rememberSaveable { mutableStateOf(asked.agents.firstOrNull()?.key) }
    var note by rememberSaveable { mutableStateOf(asked.note) }
    var speaking by remember { mutableStateOf(false) }
    var reading by rememberSaveable { mutableStateOf(false) }
    val agent = asked.agents.find { it.key == chosen }

    val title = stringResource(if (asked.finding == null) R.string.ask_who_reviews else R.string.ask_who_repairs)
    NyxSheet(onDismiss, title) { close ->
        fun send() {
            if (agent != null && online) close { onSend(agent, note) }
        }

        if (asked.agents.isEmpty()) {
            Text(stringResource(R.string.ask_nobody), style = NyxType.body, color = Nyx.colors.muted)
            return@NyxSheet
        }
        asked.agents.forEach {
            OptionRow(it.name, it.note, selected = it == agent, onSelect = { chosen = it.key })
        }
        val typing = rememberTyping(resting = true)
        ReplyField(
            note,
            { note = it },
            stringResource(R.string.ask_note_hint),
            ReplyLabels(
                stringResource(R.string.ask_note),
                stringResource(R.string.speak),
                stringResource(R.string.main_answer_send),
            ),
            ::send,
            Modifier.restsHere(typing),
            onSpeak = { speaking = true },
            canSend = agent != null && online && note.isNotBlank(),
            typing = typing,
        )
        if (speaking) VoiceSheet({ note = joined(note, it) }, { speaking = false })
        asked.text?.let { text ->
            QuietButton(
                stringResource(if (reading) R.string.ask_hide_request else R.string.ask_see_request),
                { reading = !reading },
            )
            if (reading) Request(text, note)
        }
        NyxButton(
            if (agent == null) {
                stringResource(R.string.main_answer_send)
            } else if (agent.pane == null) {
                stringResource(R.string.ask_send_new)
            } else {
                stringResource(R.string.ask_send_to, agent.name)
            },
            ::send,
            Modifier.fillMaxWidth(),
            size = ButtonSize.Main,
            enabled = agent != null && online,
        )
    }
}

/** Tells one from another, also when they have the same name. */
private val AgentTarget.key: String get() = pane?.toString() ?: "new"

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
