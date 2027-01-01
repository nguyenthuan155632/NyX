package dev.nyx.android.home.tabs

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.TabClosing
import dev.nyx.android.words.Words
import dev.nyx.android.words.rememberWords

/**
 * The name of a tab, [title] when this was opened and [given] by a person by now, if it was. An empty one gives back the one that the tab
 * makes itself. [refused] is what the Mac says.
 */
@Composable
fun RenameSheet(title: String, given: String?, online: Boolean, busy: Boolean, refused: String?, onRename: (String) -> Unit, onDismiss: () -> Unit) {
    var name by rememberSaveable { mutableStateOf(title) }
    var tried by rememberSaveable { mutableStateOf(false) }
    NyxSheet(onDismiss, stringResource(R.string.tab_rename_title)) { close ->
        val free = online && !busy

        /**
         * The same name would hold on to one that the tab made itself. But a try can have been done although no answer came: then it is
         * the way back.
         */
        fun save() {
            val isBack = tried && given != null && given != title
            if (name.trim() == title.trim() && !isBack) return close {}
            if (!free) return
            tried = true
            onRename(name.trim())
        }
        NyxField(
            name,
            { name = it },
            stringResource(R.string.tab_name),
            stringResource(R.string.tab_name_own),
            options = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            actions = KeyboardActions(onDone = { save() }),
            fill = Nyx.colors.background,
        )
        Text(stringResource(R.string.tab_name_note), style = NyxType.small, color = Nyx.colors.muted)
        Refusal(refused)
        NyxButton(stringResource(R.string.tab_rename_save), ::save, Modifier.fillMaxWidth(), size = ButtonSize.Main, enabled = free)
    }
}

/** Asked when something runs in the tab, and once more when that has [changed]. */
@Composable
fun CloseTabSheet(title: String, running: TabClosing.Running, changed: Boolean, online: Boolean, busy: Boolean, refused: String?, onClose: () -> Unit, onDismiss: () -> Unit) {
    val words = rememberWords()
    NyxSheet(onDismiss, stringResource(R.string.terminal_close_ask, title)) { close ->
        if (changed) Changed(R.string.tab_close_changed)
        Text(stringResource(R.string.tab_close_text), style = NyxType.note, color = Nyx.colors.muted)
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (line in runningLines(running, words)) Text(line, style = NyxType.path, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Refusal(refused)
        Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            NyxButton(stringResource(R.string.tab_close), onClose, Modifier.fillMaxWidth(), ButtonLook.Danger, enabled = online && !busy)
            NyxButton(stringResource(R.string.keep_it), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
    }
}

/** Nothing was closed: something else runs there than the person said yes to. */
@Composable
internal fun Changed(what: Int) =
    Text(stringResource(what), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = NyxType.note, color = Nyx.colors.bad)

/** What runs, each on a line, and how many more there are. */
internal fun runningLines(running: TabClosing.Running, words: Words): List<String> {
    val named = running.commands.filter { it.isNotBlank() }
    val more = running.others + running.commands.size - named.size + (named.size - MOST_LINES).coerceAtLeast(0)
    val rest = when {
        more == 0 -> null
        named.isEmpty() -> words.plural(R.plurals.tab_runs_unnamed, more, more)
        else -> words.plural(R.plurals.tab_runs_more, more, more)
    }
    return named.take(MOST_LINES) + listOfNotNull(rest)
}

private const val MOST_LINES = 6

@Composable
internal fun Refusal(why: String?) {
    if (why != null) Text(why, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = NyxType.small, color = Nyx.colors.bad)
}
