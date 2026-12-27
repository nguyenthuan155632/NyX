package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.PanelSheet
import dev.nyx.android.diff.Pill
import dev.nyx.android.diff.PillLook
import dev.nyx.android.diff.PillSize
import dev.nyx.android.diff.SpeakButton
import dev.nyx.android.diff.joined
import dev.nyx.android.link.Repo

/** Writes the message and commits. It goes when git has answered, whatever that is. */
@Composable
fun CommitSheet(model: ChangesModel, repo: Repo, online: Boolean, onDismiss: () -> Unit) {
    val staged = model.groups.staged
    val message = commitMessage(model.message)
    val focus = remember { FocusRequester() }
    val before = remember { model.answers }

    PanelSheet("Commit", onDismiss, handle = false) { close ->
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
                Pill(
                    if (model.writing) "${repo.agent} is writing it" else "Ask ${repo.agent} to write it",
                    model::writeMessage,
                    Modifier.weight(1f),
                    PillLook.Quiet,
                    PillSize.Small,
                    enabled = online && !model.writing,
                )
            }
            SpeakButton({ model.type(joined(model.message, it)) }, fill = Nyx.colors.sunken)
        }
        Pill(
            if (model.committing) "Committing" else commitLabel(staged.size),
            model::commit,
            Modifier.fillMaxWidth(),
            size = PillSize.Large,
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
) {
    val colors = Nyx.colors
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    val shape = RoundedCornerShape(16.dp)
    BasicTextField(
        message,
        onMessage,
        modifier.fillMaxWidth().semantics { contentDescription = "Commit message" },
        enabled = enabled,
        textStyle = NyxType.message.copy(color = colors.ink),
        minLines = rows,
        maxLines = 8,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
        interactionSource = interactions,
        cursorBrush = SolidColor(colors.accent),
    ) { field ->
        Box(
            Modifier
                .heightIn(min = height)
                .background(if (rows > 1) colors.background else colors.card, shape)
                .border(if (focused) 2.dp else 1.dp, if (focused) colors.accent else colors.line, shape)
                .padding(horizontal = 17.dp, vertical = if (rows > 1) 15.dp else 12.dp),
        ) {
            if (message.isEmpty()) Text("What changed, and why", style = NyxType.message, color = colors.muted, maxLines = 1)
            field()
        }
    }
}
