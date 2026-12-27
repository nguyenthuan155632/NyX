package dev.nyx.android.changes

import dev.nyx.android.design.NyxField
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.diff.joined
import dev.nyx.android.diff.rememberSpeech
import dev.nyx.android.link.Repo

/** Writes the message and commits. It goes when git has answered, whatever that is. */
@Composable
fun CommitSheet(model: ChangesModel, repo: Repo, online: Boolean, onDismiss: () -> Unit) {
    val staged = model.groups.staged
    val message = commitMessage(model.message)
    val focus = remember { FocusRequester() }
    val before = remember { model.answers }

    NyxSheet(onDismiss, "Commit") { close ->
        LaunchedEffect(Unit) { focus.requestFocus() }
        LaunchedEffect(model.answers) { if (model.answers != before) close {} }

        Text(commitContent(repo, staged), style = NyxType.rowText, color = Nyx.colors.muted)
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Message", style = NyxType.label)
            MessageField(model.message, model::type, Modifier.focusRequester(focus), rows = 4)
            message?.hint?.let { Text(it, style = NyxType.small, color = Nyx.colors.busy) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (repo.agent != null) {
                NyxButton(
                    if (model.writing) "${repo.agent} is writing it" else "Ask ${repo.agent} to write it",
                    model::writeMessage,
                    Modifier.weight(1f),
                    ButtonLook.Neutral,
                    ButtonSize.Small,
                    enabled = online && !model.writing,
                )
            }
            RoundButton(
                Glyphs.Microphone,
                "Speak",
                rememberSpeech { model.type(joined(model.message, it)) },
                fill = Nyx.colors.sunken,
            )
        }
        NyxButton(
            if (model.committing) "Committing" else commitLabel(staged.size),
            model::commit,
            Modifier.fillMaxWidth(),
            size = ButtonSize.Main,
            enabled = online && message != null && staged.isNotEmpty() && !model.committing,
        )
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
    "Commit message",
    "What changed, and why",
    modifier,
    singleLine = false,
    minLines = rows,
    maxLines = 8,
    height = height,
    enabled = enabled,
    options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    fill = if (rows > 1) Nyx.colors.background else Nyx.colors.card,
)
