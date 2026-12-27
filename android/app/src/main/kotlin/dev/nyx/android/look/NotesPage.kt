package dev.nyx.android.look

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.PictureRow
import dev.nyx.android.agent.pictures.PictureViewer
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.Tone
import dev.nyx.android.findings.ago
import dev.nyx.android.home.layoutTrim
import dev.nyx.android.link.Pane
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import dev.nyx.android.words.rememberWords

/** Its picture, for the viewer and the thumbnails. */
val PhoneNote.shot: Shot?
    get() = picture?.let { Shot("$id", PictureRef("note", title, PictureRef.Source.Screenshot, it.width, it.height)) }

class NotesActions(
    val back: () -> Unit,
    val openPane: (window: Long, tab: Long, pane: Pane) -> Unit,
    val clear: () -> Unit,
)

/** Everything the Mac sent to the phones, the newest first. With [first] the picture of that note is opened at once. */
@Composable
fun NotesPage(
    notes: List<PhoneNote>,
    workspace: Workspace?,
    pictures: Pictures,
    online: Boolean,
    now: Long,
    bottom: Dp,
    actions: NotesActions,
    first: Long? = null,
) = Column(Modifier.fillMaxSize()) {
    var shown by rememberSaveable { mutableStateOf(first) }
    var clearing by rememberSaveable { mutableStateOf(false) }
    BackBar(actions.back) {
        Text(
            stringResource(R.string.notes_title),
            Modifier.weight(1f).semantics { heading() },
            style = NyxType.barTitle,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (notes.isNotEmpty()) {
            QuietButton(stringResource(R.string.notes_clear), { clearing = true }, Modifier.padding(end = 8.dp), enabled = online)
        }
    }
    if (notes.isEmpty()) {
        EmptyState(Glyphs.Picture, stringResource(R.string.notes_none), stringResource(R.string.notes_none_text), tone = Tone.Quiet, bottom = bottom)
        return@Column
    }
    val list = rememberLazyListState()
    LaunchedEffect(first) {
        val place = notes.indexOfFirst { it.id == first }
        if (place > 0) list.scrollToItem(place)
    }
    LazyColumn(
        Modifier.align(Alignment.CenterHorizontally).widthIn(max = 640.dp).fillMaxSize(),
        list,
        PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp + bottom),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(notes, key = { it.id }) { note -> NoteCard(note, workspace, pictures, online, now, { shown = note.id }, actions.openPane) }
    }

    val shots = notes.mapNotNull { it.shot }
    shots.find { it.item == "$shown" }?.let { PictureViewer(shots, it, pictures, online) { shown = null } }
    if (clearing) ClearSheet(actions.clear) { clearing = false }
}

@Composable
private fun NoteCard(
    note: PhoneNote,
    workspace: Workspace?,
    pictures: Pictures,
    online: Boolean,
    now: Long,
    onPicture: () -> Unit,
    onPane: (window: Long, tab: Long, pane: Pane) -> Unit,
) = NyxCard(Modifier.fillMaxWidth(), spacing = 10.dp) {
    val colors = Nyx.colors
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(note.title, style = NyxType.cardTitle)
        note.text?.takeIf { it.isNotBlank() }?.let { Text(it, style = NyxType.rowText) }
    }
    note.shot?.let { PictureRow(listOf(it), pictures, online, { onPicture() }) }
    val place = note.pane?.let { workspace.tabOf(it) }
    val pane = note.pane?.let { workspace.pane(it) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(ago(note.at, now, rememberWords()), style = NyxType.small, color = colors.muted)
        if (place == null || pane == null) return@Row
        val (window, tab) = place
        Row(
            Modifier
                .weight(1f)
                .padding(start = 8.dp),
            horizontalArrangement = Arrangement.End,
        ) {
            Row(
                // As high as a finger needs, without room of its own in the card.
                Modifier
                    .layoutTrim(12.dp)
                    .clip(KeyShape)
                    .clickable(role = Role.Button, onClickLabel = stringResource(R.string.notes_open_pane)) { onPane(window, tab.id, pane) }
                    .heightIn(min = 48.dp)
                    .padding(horizontal = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(5.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    stringResource(R.string.notes_from, pane.name, tab.title),
                    Modifier.weight(1f, fill = false),
                    style = NyxType.label,
                    color = colors.onTint,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                GlyphIcon(Glyphs.Forward, 15.dp, colors.onTint)
            }
        }
    }
}

/** They go for every phone, and nothing brings them back. */
@Composable
private fun ClearSheet(onClear: () -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss, stringResource(R.string.notes_clear_ask)) { close ->
    Text(stringResource(R.string.notes_clear_text), style = NyxType.note, color = Nyx.colors.muted)
    NyxButton(stringResource(R.string.notes_clear), { close(onClear) }, Modifier.fillMaxWidth(), ButtonLook.Danger)
    NyxButton(stringResource(R.string.keep_it), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
}
