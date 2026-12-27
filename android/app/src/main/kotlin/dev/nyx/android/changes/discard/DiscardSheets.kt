package dev.nyx.android.changes.discard

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.ask.rememberTapGate
import dev.nyx.android.agent.rememberCopy
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.words.rememberWords

/** The question before anything is discarded, and what went wrong with it. [name] is that of the repository with an id. */
@Composable
internal fun DiscardSheets(discarding: Discarding, name: (repo: String) -> String?, online: Boolean) {
    discarding.question?.let { DiscardSheet(it, name(it.repo), online, discarding::discard, discarding::leaveIt) }
    discarding.trouble?.let { TroubleSheet(it, name(it.repo), discarding::knowsTrouble) }
}

/** To leave everything as it is is the large button: this is one of the few things here that take something away. */
@Composable
private fun DiscardSheet(question: Question, repo: String?, online: Boolean, onDiscard: (Question) -> Unit, onDismiss: () -> Unit) {
    val words = rememberWords()
    val gate = rememberTapGate("discard")
    NyxSheet(onDismiss, question.title(words)) { close ->
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (name in question.named(words)) {
                Text(name, style = NyxType.path, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.StartEllipsis)
            }
            // Two repositories can have a file of the same path.
            if (repo != null) InRepository(repo)
        }
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (sentence in question.outcome(words)) Text(sentence, style = NyxType.note)
        }
        Text(stringResource(if (online) R.string.discard_kept else R.string.discard_offline), style = NyxType.small, color = Nyx.colors.muted)
        NyxButton(stringResource(R.string.cancel), { close {} }, Modifier.fillMaxWidth())
        NyxButton(
            stringResource(R.string.discard_do),
            { gate.answer { close { onDiscard(question) } } },
            Modifier.fillMaxWidth(),
            ButtonLook.Danger,
            enabled = online,
        )
    }
}

@Composable
private fun InRepository(name: String) =
    Text(stringResource(R.string.discard_in, name), style = NyxType.small, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)

/** What the Mac said, all of it: it can have the folder in it where everything is kept. */
@Composable
private fun TroubleSheet(trouble: Trouble, repo: String?, onDismiss: () -> Unit) {
    val copy = rememberCopy()
    val title = when {
        trouble.unheard -> R.string.discard_unheard
        trouble.undo -> R.string.discard_not_back
        else -> R.string.discard_not_done
    }
    NyxSheet(onDismiss, stringResource(title)) { close ->
        // Another one can be shown by now.
        if (repo != null) InRepository(repo)
        SelectionContainer { Text(trouble.message, style = NyxType.note) }
        if (trouble.unheard) Text(stringResource(R.string.discard_unheard_text), style = NyxType.small, color = Nyx.colors.muted)
        NyxButton(stringResource(R.string.discard_copy), { copy(trouble.message) }, Modifier.fillMaxWidth(), ButtonLook.Outlined, glyph = Glyphs.Copy)
        NyxButton(stringResource(R.string.close), { close {} }, Modifier.fillMaxWidth())
    }
}
