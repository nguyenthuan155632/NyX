package dev.nyx.android.council

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.design.described
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.Loaded
import dev.nyx.android.settings.PageBar
import dev.nyx.android.settings.SettingsColumn

/** Evidence in short: what it shows, who brings it, and the beginning of what was written. The rest is on the Mac. */
@Composable
fun EvidenceScreen(evidence: Loaded<CouncilEvidence>, around: Around, readAgain: () -> Unit) = Column(Modifier.fillMaxSize()) {
    PageBar(stringResource(R.string.council_evidence), around.back)
    when (evidence) {
        is Loaded.Ready -> SettingsColumn(around.bottom, 16.dp) { Evidence(evidence.value) }
        is Loaded.Failed -> EmptyState(Glyphs.Risk, stringResource(R.string.council_evidence_unreadable), evidence.message, tone = Tone.Problem, bottom = around.bottom) {
            NyxButton(stringResource(R.string.try_again), readAgain, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
        Loaded.Loading -> SettingsColumn(around.bottom, 16.dp) { SkeletonBar(14.dp, Modifier.fillMaxWidth().described(stringResource(R.string.council_reading))) }
    }
}

@Composable
private fun Evidence(it: CouncilEvidence) {
    Column(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(6.dp)) {
        Text(it.title, Modifier.semantics { heading() }, style = NyxType.question)
        if (it.shows.isNotBlank()) Text(it.shows, style = NyxType.message)
        val from = if (it.from == CouncilTurn.PERSON) stringResource(R.string.council_you) else it.from
        Text(stringResource(R.string.council_evidence_from, from), style = NyxType.small, color = Nyx.colors.muted)
        // An agent can say anything. What NyX saw is another thing.
        Tag(stringResource(if (it.isSeen) R.string.council_seen_by_nyx else R.string.council_only_told), if (it.isSeen) Tone.Finished else Tone.Working)
    }
    if (it.command.isEmpty() && it.head.isBlank()) return
    NyxCard(Modifier.fillMaxWidth()) {
        if (it.command.isNotEmpty()) Text(it.command.joinToString(" "), style = NyxType.count)
        if (it.head.isNotBlank()) Text(it.head, Modifier.horizontalScroll(rememberScrollState()), style = NyxType.path, softWrap = false)
        if (it.cut || it.partial) Text(stringResource(if (it.cut) R.string.council_evidence_cut else R.string.council_evidence_partial), style = NyxType.small, color = Nyx.colors.muted)
    }
}
