package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.changes.discard.discardable
import dev.nyx.android.design.CappedFontScale
import dev.nyx.android.design.ChangeCount
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Menu
import dev.nyx.android.design.MenuItem
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.described
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.bones
import dev.nyx.android.diff.cardRow
import dev.nyx.android.diff.insideCard
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.words.rememberWords

/** What is staged and what is not. [selected] is the file shown beside the list; [above] and [below] stand around the files. */
@Composable
fun FileList(
    groups: FileGroups,
    online: Boolean,
    selected: FileKey?,
    list: LazyListState,
    padding: PaddingValues,
    onOpen: (FileKey) -> Unit,
    onMove: (List<ChangedFile>) -> Unit,
    modifier: Modifier = Modifier,
    /** Whether the counts have to share a line with the folder. */
    narrow: Boolean = false,
    /** Asks whether to discard a file. Null when the Mac does not do that. */
    onDiscard: ((ChangedFile) -> Unit)? = null,
    onDiscardAll: () -> Unit = {},
    below: LazyListScope.() -> Unit = {},
    above: LazyListScope.() -> Unit = {},
) {
    val words = rememberWords()
    LazyColumn(
        modifier.fillMaxSize().alpha(if (online) 1f else 0.6f),
        state = list,
        contentPadding = padding,
    ) {
        above()
        group(words.text(R.string.changes_staged), words.text(R.string.changes_unstage), words.text(R.string.changes_unstage_all), groups.staged, groups.staged, online, narrow, selected, onOpen, onMove, null, null)
        group(words.text(R.string.changes_not_staged), words.text(R.string.changes_stage), words.text(R.string.changes_stage_all), groups.unstaged, groups.stageable, online, narrow, selected, onOpen, onMove, onDiscard, onDiscardAll.takeIf { onDiscard != null && groups.discardable.isNotEmpty() })
        below()
        item { Spacer(Modifier.height(16.dp)) }
    }
}

private fun LazyListScope.group(
    title: String,
    action: String,
    all: String,
    files: List<ChangedFile>,
    /** Those that [all] moves. */
    together: List<ChangedFile>,
    online: Boolean,
    narrow: Boolean,
    selected: FileKey?,
    onOpen: (FileKey) -> Unit,
    onMove: (List<ChangedFile>) -> Unit,
    onDiscard: ((ChangedFile) -> Unit)?,
    onDiscardAll: (() -> Unit)?,
) {
    if (files.isEmpty()) return
    item(key = title, contentType = "group") {
        Row(
            Modifier.padding(start = 4.dp, end = 8.dp, top = 12.dp, bottom = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // With a large font it takes two lines, and what can be pressed keeps its room.
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                CappedFontScale(1.6f) { Text(title, Modifier.weight(1f, fill = false).semantics { heading() }, style = NyxType.rowTitle) }
                Text("${files.size}", style = DiffType.count, color = Nyx.colors.muted)
            }
            if (together.isNotEmpty()) QuietButton(all, { onMove(together) }, enabled = online)
            // In a menu, as a thumb that is after the other button must not find it.
            if (onDiscardAll != null) {
                Box {
                    var open by remember { mutableStateOf(false) }
                    GlyphButton(Glyphs.More, stringResource(R.string.discard_menu), { open = true })
                    Menu(open, { open = false }, listOf(MenuItem(stringResource(R.string.discard_all), Glyphs.Undo, grave = true, enabled = online, onDiscardAll)))
                }
            }
        }
    }
    itemsIndexed(files, key = { _, it -> "$title ${it.path}" }, contentType = { _, _ -> "file" }) { index, file ->
        val first = index == 0
        val last = index == files.lastIndex
        val move = { onMove(listOf(file)) }
        val stage = SwipeAction(action, if (file.staged) Glyphs.Minus else Glyphs.Plus, onAction = move)
        val discard = onDiscard?.takeIf { file.discard != null }?.let { SwipeAction(stringResource(R.string.discard_ask), Glyphs.Undo, grave = true) { it(file) } }
        SwipeRow(stage, discard, online, Modifier.animateItem().cardRow(first, last).insideCard(first, last)) {
            // The room of the card and the line below belong to the row and go with it.
            Column(Modifier.padding(top = if (first) 4.dp else 0.dp, bottom = if (last) 4.dp else 0.dp)) {
                FileRow(file, listOfNotNull(stage, discard), online, narrow, file.key == selected, { onOpen(file.key) }, move)
                if (!last) Divider(Modifier.padding(start = 52.dp, end = 4.dp))
            }
        }
    }
}

@Composable
private fun FileRow(
    file: ChangedFile,
    /** What drawing the row aside does, for a screen reader. */
    actions: List<SwipeAction>,
    online: Boolean,
    narrow: Boolean,
    selected: Boolean,
    onOpen: () -> Unit,
    onMove: () -> Unit,
) {
    val colors = Nyx.colors
    var menu by remember { mutableStateOf(false) }
    Row(
        Modifier
            .padding(horizontal = 4.dp)
            .background(if (selected) colors.sunken else colors.card, RoundedCornerShape(15.dp)),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 60.dp)
                .clip(RoundedCornerShape(14.dp))
                .combinedClickable(onLongClickLabel = stringResource(R.string.discard_menu), onLongClick = { menu = true }, onClick = onOpen)
                .semantics {
                    this.selected = selected
                    if (online) customActions = actions.map { CustomAccessibilityAction(it.label) { it.onAction(); true } }
                }
                .padding(start = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // In a box of its own: a menu takes a place in the row all the same.
            Box {
                KindLetter(file.kind)
                Menu(menu, { menu = false }, actions.map { MenuItem(it.label, it.glyph, it.grave, online, it.onAction) })
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(file.name, style = DiffType.fileName, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    val where = file.from?.let { stringResource(R.string.changes_from, it) } ?: file.folder
                    if (where.isNotEmpty()) {
                        Text(
                            where,
                            Modifier.weight(1f, fill = false),
                            style = DiffType.folder,
                            color = colors.muted,
                            maxLines = 1,
                            overflow = TextOverflow.StartEllipsis,
                        )
                    }
                    if (narrow) ChangeCount(file.added, file.removed)
                }
            }
            if (!narrow) ChangeCount(file.added, file.removed)
        }
        RoundButton(
            if (file.staged) Glyphs.Minus else Glyphs.Plus,
            stringResource(if (file.staged) R.string.changes_unstage_file else R.string.changes_stage_file, file.path),
            onMove,
            icon = 21.dp,
            color = colors.onTint,
            enabled = online,
        )
    }
}

@Composable
private fun KindLetter(kind: Kind) {
    val colors = Nyx.colors
    val (ground, color) = when (kind) {
        Kind.Modified -> Nyx.colors.busySoft to colors.busy
        Kind.Added, Kind.Untracked -> Nyx.colors.goodSoft to colors.good
        Kind.Renamed -> Nyx.colors.runningSoft to colors.running
        Kind.Deleted, Kind.Conflicted -> Nyx.colors.badSoft to colors.bad
    }
    Box(
        Modifier.size(26.dp).background(ground, RoundedCornerShape(8.dp)),
        contentAlignment = Alignment.Center,
    ) { CappedFontScale { Text(kind.letter, Modifier.described(stringResource(kind.word)), style = DiffType.letter, color = color) } }
}

/** Two groups that are not there yet. */
@Composable
fun FileBones(modifier: Modifier = Modifier) {
    Column(modifier.bones(stringResource(R.string.changes_reading)), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for ((title, shares) in listOf(90.dp to listOf(0.6f, 0.48f), 110.dp to listOf(0.66f, 0.42f, 0.55f))) {
            SkeletonBar(15.dp, Modifier.padding(start = 4.dp, top = 16.dp, bottom = 4.dp).width(title))
            NyxCard(spacing = 22.dp) {
                for (share in shares) {
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        SkeletonBar(26.dp, Modifier.width(26.dp), corner = 8.dp)
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            SkeletonBar(14.dp, Modifier.fillMaxWidth(share))
                            SkeletonBar(11.dp, Modifier.fillMaxWidth(0.3f))
                        }
                        SkeletonBar(13.dp, Modifier.width(54.dp))
                    }
                }
            }
        }
    }
}
