package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.ChangeCount
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.DiffView
import dev.nyx.android.diff.FileBar
import dev.nyx.android.diff.Mark
import dev.nyx.android.diff.PageLayout
import dev.nyx.android.diff.WrapSwitch
import dev.nyx.android.diff.rememberDiffRows
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Loaded

/**
 * The diff of one file. Alone on the screen it has a way back and on to the next file. [marks] are the lines that
 * [inset] says something of.
 */
@Composable
fun DiffPage(
    model: ChangesModel,
    file: ChangedFile,
    layout: PageLayout,
    online: Boolean,
    wrap: Boolean,
    onWrap: (Boolean) -> Unit,
    bottom: Dp,
    marks: List<Mark> = emptyList(),
    offline: @Composable () -> Unit = {},
    /** Asks whether to discard it. Null when the Mac does not do that. */
    onDiscard: ((ChangedFile) -> Unit)? = null,
    inset: @Composable (id: String) -> Unit = {},
) {
    val all = model.groups.all
    val index = all.indexOfFirst { it.key == file.key }
    val alone = layout == PageLayout.One
    Column(Modifier.fillMaxSize()) {
        FileBar(
            file.name,
            stringResource(R.string.position_of, index + 1, all.size),
            if (alone) model::close else null,
            onDiscard?.takeIf { file.discard != null }?.let { ask ->
                { RoundButton(Glyphs.Undo, stringResource(R.string.discard_file, file.name), { ask(file) }, color = Nyx.colors.bad, enabled = online) }
            },
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (file.folder.isNotEmpty()) {
                    Text(
                        file.folder,
                        Modifier.weight(1f, fill = false).padding(end = 8.dp),
                        style = NyxType.path,
                        color = Nyx.colors.muted,
                        maxLines = 1,
                        overflow = TextOverflow.StartEllipsis,
                    )
                }
                ChangeCount(file.added, file.removed)
            }
        }
        offline()
        if (layout != PageLayout.Low) {
            Toolbar(file.staged, online, wrap, onWrap) { model.move(listOf(file)) }
        }
        Divider()
        // Another file begins at its top. The same one stays where it is while it is read again.
        key(file.path) {
            Body(
                model.diff,
                wrap,
                marks,
                Modifier.weight(1f).fillMaxWidth(),
                large = layout == PageLayout.Roomy,
                bottom = 24.dp + if (alone) 0.dp else bottom,
                onAgain = { model.open(file.key) },
                inset,
            )
        }
        if (alone) {
            Divider()
            Row(
                Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 6.dp + bottom),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                for ((label, step) in listOf(R.string.changes_previous to -1, R.string.changes_next to 1)) {
                    val next = all.getOrNull(index + step)
                    NyxButton(
                        stringResource(label),
                        { next?.let { model.open(it.key) } },
                        Modifier.weight(1f),
                        ButtonLook.Outlined,
                        enabled = next != null,
                    )
                }
            }
        }
    }
}

/** How long lines are shown, and the button that stages the file, which is only a sign where room is short. */
@Composable
private fun Toolbar(staged: Boolean, online: Boolean, wrap: Boolean, onWrap: (Boolean) -> Unit, onMove: () -> Unit) {
    val action = if (staged) stringResource(R.string.changes_unstage) else stringResource(R.string.changes_stage)
    val glyph = if (staged) Glyphs.Minus else Glyphs.Plus
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) {
        val short = maxWidth < 290.dp * LocalDensity.current.fontScale.coerceAtLeast(1f)
        Row(verticalAlignment = Alignment.CenterVertically) {
            WrapSwitch(wrap, onWrap)
            Spacer(Modifier.weight(1f))
            if (short) {
                val color = if (online) Nyx.colors.onTint else Nyx.colors.muted
                val fill = if (online) Nyx.colors.tint else Nyx.colors.sunken
                RoundButton(glyph, action, onMove, fill = fill, color = color, enabled = online)
            } else {
                NyxButton(action, onMove, look = ButtonLook.Tinted, size = ButtonSize.Small, enabled = online, glyph = glyph)
            }
        }
    }
}

@Composable
private fun Body(
    diff: Loaded<FileDiff>,
    wrap: Boolean,
    marks: List<Mark>,
    modifier: Modifier,
    large: Boolean,
    bottom: Dp,
    onAgain: () -> Unit,
    inset: @Composable (id: String) -> Unit,
) {
    val list = rememberLazyListState()
    val instead: @Composable (String) -> Unit = { text ->
        Column(modifier.background(Nyx.colors.card).padding(20.dp), Arrangement.spacedBy(14.dp)) {
            Text(text, style = DiffType.explanation, color = Nyx.colors.muted)
            if (diff is Loaded.Failed) NyxButton(stringResource(R.string.try_again), onAgain, look = ButtonLook.Tinted, size = ButtonSize.Small)
        }
    }
    when (diff) {
        Loaded.Loading -> Column(modifier.background(Nyx.colors.card)) {}
        is Loaded.Failed -> instead(diff.message.ifEmpty { stringResource(R.string.mac_could_not) })
        is Loaded.Ready -> when {
            diff.value.binary -> instead(stringResource(R.string.changes_not_text))
            diff.value.hunks.isEmpty() -> instead(stringResource(R.string.changes_no_line))
            else -> {
                val rows = rememberDiffRows(diff.value, marks) ?: return Column(modifier.background(Nyx.colors.card)) {}
                val code = if (large) DiffType.codeLarge else DiffType.code
                DiffView(rows, wrap, modifier, code, list, bottom, inset)
            }
        }
    }
}
