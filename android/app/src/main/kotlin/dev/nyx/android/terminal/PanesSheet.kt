package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SplitPanes
import dev.nyx.android.home.StateIcon
import dev.nyx.android.home.tabs.Changed
import dev.nyx.android.link.Pane
import dev.nyx.android.words.Words
import dev.nyx.android.words.paneStatus
import dev.nyx.android.words.rememberWords

class PaneActions(
    val open: (Long) -> Unit,
    val split: (right: Boolean) -> Unit,
    val newTab: () -> Unit,
    val close: () -> Unit,
)

/** The split of the tab with what each pane does. [enabled] is false while nothing can be changed. */
@Composable
fun PanesSheet(place: TerminalPlace, now: Long, enabled: Boolean, actions: PaneActions, onDismiss: () -> Unit) {
    NyxSheet(onDismiss) { close ->
        Text(
            stringResource(R.string.terminal_panes_in, place.title(rememberWords())),
            Modifier.semantics { heading() },
            style = NyxType.question,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        place.tab?.layout?.let { layout ->
            Box(Modifier.fillMaxWidth().height(maxOf(212.dp, 106.dp * layout.stacked()))) {
                SplitPanes(layout, 8.dp) { id ->
                    val pane = place.panes.find { it.id == id }
                    if (pane != null) PaneCard(pane, id == place.pane, now) { close { actions.open(id) } }
                }
            }
        }
        val here = enabled && place.current != null
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val action = Modifier.weight(1f)
            Action(Glyphs.Split, stringResource(R.string.terminal_split_right), here, action) { close { actions.split(true) } }
            Action(Glyphs.SplitDown, stringResource(R.string.terminal_split_down), here, action) { close { actions.split(false) } }
            Action(Glyphs.Plus, stringResource(R.string.home_new_tab), enabled, action) { close(actions.newTab) }
            Action(Glyphs.No, stringResource(R.string.close), here, action, bad = true) { close(actions.close) }
        }
        Text(stringResource(R.string.terminal_close_asks), style = NyxType.small, color = Nyx.colors.muted)
    }
}

@Composable
private fun PaneCard(pane: Pane, here: Boolean, now: Long, onOpen: () -> Unit) {
    val words = rememberWords()
    val colors = Nyx.colors
    val shape = RoundedCornerShape(14.dp)
    Column(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(if (here) colors.tint else colors.sunken)
            .border(if (here) 2.dp else 1.dp, if (here) colors.accent else colors.line, shape)
            .clickable(role = Role.Button, onClick = onOpen)
            .padding(12.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
            StateIcon(pane.state, 17.dp)
            Text(pane.name, style = NyxType.rowTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(
            if (here) stringResource(R.string.terminal_here) else cardStatus(pane, now, words),
            style = TerminalType.cardStatus,
            color = if (here) colors.ink else colors.muted,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A card has less room than a row of the workspace: of a running command only its name is said. */
private fun cardStatus(pane: Pane, now: Long, words: Words): String =
    pane.detail?.takeIf { pane.state == Pane.State.Running && it.isNotBlank() } ?: paneStatus(pane, now, words)

@Composable
private fun Action(
    glyph: Glyph,
    text: String,
    enabled: Boolean,
    modifier: Modifier,
    bad: Boolean = false,
    onClick: () -> Unit,
) {
    val color = if (bad) Nyx.colors.bad else Nyx.colors.ink
    Column(
        modifier
            .heightIn(min = 76.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .clip(RoundedCornerShape(16.dp))
            .background(if (bad) Nyx.colors.badSoft else Nyx.colors.sunken)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        GlyphIcon(glyph, 23.dp, color)
        Text(text, style = NyxType.smallMedium, color = color, textAlign = TextAlign.Center)
    }
}

/** Asked when the pane is running [command], and once more when that has [changed]. */
@Composable
fun ClosePaneSheet(name: String, command: String?, changed: Boolean, onClose: () -> Unit, onDismiss: () -> Unit) {
    NyxSheet(onDismiss) { close ->
        Text(stringResource(R.string.terminal_close_ask, name), Modifier.semantics { heading() }, style = NyxType.question)
        if (changed) Changed(R.string.terminal_close_changed)
        Text(
            if (command == null || command == name) stringResource(R.string.terminal_close_text) else
                stringResource(R.string.terminal_close_text_of, command),
            style = NyxType.note,
            color = Nyx.colors.muted,
        )
        Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            NyxButton(stringResource(R.string.terminal_close_pane), { close(onClose) }, Modifier.fillMaxWidth())
            NyxButton(stringResource(R.string.keep_it), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
    }
}
