package dev.nyx.android.findings

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.diff.DiffRow
import dev.nyx.android.diff.DiffView
import dev.nyx.android.diff.FileBar
import dev.nyx.android.diff.diffRows
import dev.nyx.android.diff.mark
import dev.nyx.android.diff.rememberDiffRows
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.FindingLines
import dev.nyx.android.link.Loaded
import dev.nyx.android.words.Words
import dev.nyx.android.words.rememberWords

/**
 * A finding with the lines it is about. [onBack] is null beside the list; the actions then stand in the card.
 * [offline] is drawn under the title while the Mac is away.
 */
@Composable
fun FindingPage(
    model: FindingsModel,
    finding: Finding,
    now: Long,
    online: Boolean,
    bottom: Dp,
    onBack: (() -> Unit)?,
    offline: @Composable () -> Unit = {},
) {
    val listed = model.listed
    val actions = actionsOf(finding, model.now)
    val position = listed.indexOfFirst { it.id == finding.id } + 1
    Column(Modifier.fillMaxSize()) {
        FileBar(finding.fileName, stringResource(R.string.position_of, position, listed.size), onBack) {
            Text(
                finding.placeInWords(rememberWords()),
                style = NyxType.path,
                color = Nyx.colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        offline()
        if (finding.standing == Standing.Stale) {
            Banner(
                stringResource(R.string.finding_lines_changed),
                Glyphs.QuestionThin,
                Tone.Working,
                UnderBar,
            )
        }
        Divider()
        val lines = model.lines
        val words = rememberWords()
        val rows = remember(lines, finding, words) { findingRows(finding, lines, words) }
        DiffView(rows, wrap = true, Modifier.weight(1f), bottom = 14.dp + if (onBack == null) bottom else 0.dp) {
            FindingCard(
                finding,
                now,
                Modifier.padding(start = 12.dp, end = 12.dp, top = 14.dp),
                asReviewed = finding.standing == Standing.Stale && !model.now,
                actions = if (onBack != null) null else ({ ActionFlow(actions, online) { model.act(it, finding) } }),
            )
        }
        if (onBack != null) ActionBar(actions, online, bottom) { model.act(it, finding) }
    }
}

/** The lines with the finding beneath them. It is there too while they are read, and when there are none. */
fun findingRows(finding: Finding, lines: Loaded<FindingLines>, words: Words): List<DiffRow> {
    val rows = when (lines) {
        Loaded.Loading -> listOf(DiffRow.Head(words.text(R.string.finding_reading)))
        is Loaded.Failed -> listOf(DiffRow.Notice(lines.message.ifEmpty { words.text(R.string.mac_could_not) }))
        is Loaded.Ready -> {
            val rows = diffRows(FileDiff(finding.path, listOf(lines.value.hunk)), words, listOf(finding.mark()))
            val then = lines.value.stale
            rows.map { if (then && it is DiffRow.Head) DiffRow.Head(words.text(R.string.finding_then, it.title)) else it }
        }
    }
    return if (rows.any { it is DiffRow.Inset }) rows else rows + DiffRow.Inset(finding.id)
}

/** What a repair changed. */
@Composable
fun RepairPage(finding: Finding, repair: Loaded<FileDiff>, bottom: Dp, onBack: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        FileBar(finding.fileName, null, onBack) {
            Text(
                finding.repair?.let { stringResource(R.string.finding_changed_by, it.by) }
                    ?: stringResource(R.string.finding_changed),
                style = NyxType.small,
                color = Nyx.colors.muted,
            )
        }
        Divider()
        when (repair) {
            Loaded.Loading -> Unit
            is Loaded.Failed -> Text(
                repair.message.ifEmpty { stringResource(R.string.mac_could_not) },
                Modifier.padding(20.dp),
                color = Nyx.colors.muted,
            )
            is Loaded.Ready -> rememberDiffRows(repair.value)?.let {
                Box(Modifier.weight(1f)) { DiffView(it, wrap = true, Modifier.fillMaxSize(), bottom = bottom) }
            }
        }
    }
}
