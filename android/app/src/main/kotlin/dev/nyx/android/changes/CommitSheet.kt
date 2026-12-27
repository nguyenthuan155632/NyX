package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.design.typedInto
import dev.nyx.android.diff.joined
import dev.nyx.android.link.Repo
import dev.nyx.android.voice.VoiceSheet
import dev.nyx.android.words.rememberWords

/** Writes the message and commits. It goes when git has answered, whatever that is. */
@Composable
fun CommitSheet(model: ChangesModel, repo: Repo, online: Boolean, onDismiss: () -> Unit) {
    val staged = model.groups.staged
    val message = commitMessage(model.message)
    val before = remember { model.answers }

    var speaking by remember { mutableStateOf(false) }
    NyxSheet(onDismiss, stringResource(R.string.changes_commit)) { close ->
        val typing = rememberTyping(resting = true)
        LaunchedEffect(model.answers) { if (model.answers != before) close {} }

        Text(commitContent(repo, staged, rememberWords()), style = NyxType.rowText, color = Nyx.colors.muted)
        Column(Modifier.restsHere(typing), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.changes_message), style = NyxType.label)
            MessageField(model.message, model::type, Modifier.typedInto(typing), rows = 4)
            // The page and what it says are behind this sheet.
            model.note?.let { Text(it.text(rememberWords()), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = NyxType.small, color = Nyx.colors.bad) }
            message?.tooLong?.let { Text(stringResource(R.string.changes_long_summary, it, SUMMARY_LENGTH), style = NyxType.small, color = Nyx.colors.busy) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val writer = model.writer
            val agent = writer ?: repo.agent
            if (agent != null) {
                NyxButton(
                    stringResource(if (writer != null) R.string.changes_writing else R.string.changes_ask_write, agent),
                    { typing.putAway(); model.writeMessage() },
                    Modifier.weight(1f),
                    ButtonLook.Neutral,
                    ButtonSize.Small,
                    enabled = online && writer == null,
                )
            }
            RoundButton(
                Glyphs.Microphone,
                stringResource(R.string.speak),
                { typing.putAway(); speaking = true },
                fill = Nyx.colors.sunken,
            )
        }
        NyxButton(
            if (model.committing) stringResource(R.string.changes_committing) else commitLabel(staged.size, rememberWords()),
            { typing.putAway(); model.commit() },
            Modifier.fillMaxWidth(),
            size = ButtonSize.Main,
            enabled = online && message != null && staged.isNotEmpty() && !model.committing,
        )
        if (speaking) VoiceSheet({ model.type(joined(model.message, it)) }, { speaking = false })
    }
}

/** The message: its first line is the summary, what follows after an empty line the body. */
@Composable
fun MessageField(
    message: String,
    onMessage: (String) -> Unit,
    modifier: Modifier = Modifier,
    rows: Int = 1,
    height: Dp = 52.dp,
    enabled: Boolean = true,
) = NyxField(
    message,
    onMessage,
    stringResource(R.string.changes_message_label),
    stringResource(R.string.changes_message_hint),
    modifier,
    singleLine = false,
    minLines = rows,
    maxLines = 8,
    height = height,
    enabled = enabled,
    options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    fill = if (rows > 1) Nyx.colors.background else Nyx.colors.card,
)
