package dev.nyx.android.findings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.markdown.Words
import dev.nyx.android.agent.markdown.parseInline
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.diff.DiffType
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Severity
import dev.nyx.android.words.rememberWords

@Composable
fun SeverityChip(severity: Severity) {
    val name = stringResource(
        when (severity) {
            Severity.Critical -> R.string.severity_critical
            Severity.High -> R.string.severity_high
            Severity.Medium -> R.string.severity_medium
            Severity.Low -> R.string.severity_low
        },
    )
    when (severity) {
        Severity.Critical -> Tag(name, Tone.Grave)
        Severity.High -> Tag(name, Tone.Problem)
        Severity.Medium -> Tag(name, Tone.Working)
        Severity.Low -> Tag(name, Tone.Running)
    }
}

@Composable
fun StandingChip(finding: Finding) {
    val standing = finding.standing
    val name = stringResource(standing.label)
    when (standing) {
        Standing.Open, Standing.Acknowledged -> Tag(name, Tone.Neutral)
        Standing.Assigned ->
            Tag(finding.assignee?.let { stringResource(R.string.finding_has_it, it) } ?: name, Tone.Working)
        Standing.Failed -> Tag(name, Tone.Problem)
        Standing.Repaired -> Tag(name, Tone.Finished)
        Standing.Stale, Standing.Dismissed -> Tag(name, Tone.Quiet)
    }
}

/** A finding beneath its lines. [actions] stand in the card where the page has no bar for them. */
@Composable
fun FindingCard(
    finding: Finding,
    now: Long,
    modifier: Modifier = Modifier,
    /** The lines above are those of the review, not those of the file. */
    asReviewed: Boolean = false,
    actions: (@Composable () -> Unit)? = null,
) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier
            .widthIn(max = 636.dp)
            .fillMaxWidth()
            .background(colors.background, shape)
            .border(1.dp, colors.line, shape)
            .padding(17.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            SeverityChip(finding.severity)
            StandingChip(finding)
            Text(
                stringResource(R.string.finding_by, finding.reviewer),
                Modifier.weight(1f),
                style = NyxType.small,
                color = colors.muted,
                textAlign = TextAlign.End,
                maxLines = 1,
            )
        }
        val title = remember(finding.title) { parseInline(finding.title) }
        val text = remember(finding.text) { parseInline(finding.text) }
        Words(title, DiffType.findingTitle, colors.ink, Modifier.semantics { heading() })
        Words(text, DiffType.finding, colors.ink)
        if (asReviewed) {
            Text(stringResource(R.string.finding_as_reviewed), style = NyxType.rowText, color = colors.muted)
        }
        finding.repair?.let {
            Divider()
            Said(Glyphs.Done, colors.good, repairNote(it, now, rememberWords()))
        }
        finding.check?.let {
            Said(
                if (it.passed) Glyphs.Done else Glyphs.CrossSmall,
                if (it.passed) colors.good else colors.bad,
                checkNote(it, rememberWords()),
            )
        }
        actions?.invoke()
    }
}

@Composable
private fun Said(glyph: Glyph, color: Color, text: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        GlyphIcon(glyph, 20.dp, color)
        Text(text, Modifier.weight(1f), style = DiffType.count)
    }
}
