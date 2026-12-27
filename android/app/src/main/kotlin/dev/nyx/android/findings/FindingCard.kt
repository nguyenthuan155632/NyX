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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.diff.Chip
import dev.nyx.android.diff.DiffGlyphs
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.diffColors
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Severity

@Composable
fun SeverityChip(severity: Severity) {
    val colors = Nyx.colors
    val soft = diffColors
    when (severity) {
        Severity.Critical -> Chip(severity.name, colors.bad, colors.background)
        Severity.High -> Chip(severity.name, soft.softBad, colors.bad)
        Severity.Medium -> Chip(severity.name, soft.softBusy, colors.busy)
        Severity.Low -> Chip(severity.name, soft.softRunning, colors.running)
    }
}

@Composable
fun StandingChip(finding: Finding) {
    val colors = Nyx.colors
    val soft = diffColors
    when (val standing = finding.standing) {
        Standing.Open, Standing.Acknowledged -> Chip(standing.label, colors.sunken, colors.ink)
        Standing.Assigned ->
            Chip(finding.assignee?.let { "$it has it" } ?: standing.label, soft.softBusy, colors.busy)
        Standing.Failed -> Chip(standing.label, soft.softBad, colors.bad)
        Standing.Repaired -> Chip(standing.label, soft.softGood, colors.good)
        Standing.Stale, Standing.Dismissed -> Chip(standing.label, colors.sunken, colors.muted)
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
                "By ${finding.reviewer}",
                Modifier.weight(1f),
                style = NyxType.small,
                color = colors.muted,
                textAlign = TextAlign.End,
                maxLines = 1,
            )
        }
        Text(finding.title, Modifier.semantics { heading() }, style = DiffType.findingTitle)
        Text(finding.text, style = DiffType.finding)
        if (asReviewed) {
            Text("Shown as it was at the time of the review.", style = NyxType.rowText, color = colors.muted)
        }
        finding.repair?.let {
            Divider()
            Said(DiffGlyphs.DoneBold, colors.good, repairNote(it, now))
        }
        finding.check?.let {
            Said(
                if (it.passed) DiffGlyphs.DoneBold else DiffGlyphs.CrossBold,
                if (it.passed) colors.good else colors.bad,
                checkNote(it),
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
