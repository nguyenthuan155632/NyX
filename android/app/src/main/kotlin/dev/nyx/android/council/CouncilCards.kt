package dev.nyx.android.council

import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.NeedKind
import dev.nyx.android.words.Words
import dev.nyx.android.words.rememberWords

/** What leads from the home screen to the Councils. */
class CouncilEntries(
    /** The one for which most waits first. */
    val all: List<CouncilEntry>,
    val open: (CouncilEntry) -> Unit,
)

/** Over the tabs, and only while there is a Council. Those that wait for nobody are in lines under the first. */
fun LazyListScope.councilCards(entries: CouncilEntries?, modifier: Modifier = Modifier) {
    val all = entries?.all?.filter { !it.closed }.orEmpty()
    if (entries == null || all.isEmpty()) return
    item(key = "council ${all.first().id}", contentType = "council") { FirstCouncil(all.first(), modifier) { entries.open(all.first()) } }
    if (all.size > 1) item(key = "councils") {
        ListCard(modifier) {
            all.drop(1).forEachIndexed { at, entry ->
                if (at > 0) RowDivider(afterGlyph = true)
                ListRow(entry.title, note = entry.line(rememberWords()), glyph = Glyphs.Agents, onClick = { entries.open(entry) })
            }
        }
    }
}

@Composable
private fun FirstCouncil(entry: CouncilEntry, modifier: Modifier, onOpen: () -> Unit) = NyxCard(modifier.fillMaxWidth(), onOpen, spacing = 12.dp) {
    val words = rememberWords()
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(stringResource(R.string.council_card, phaseWord(entry.phase, entry.paused, entry.closed, words)), style = NyxType.label, color = Nyx.colors.muted)
        Text(entry.title, Modifier.semantics { heading() }, style = NyxType.cardTitle, maxLines = 2, overflow = TextOverflow.Ellipsis)
        val need = entry.need ?: return@Column
        Text(entry.line(words), style = NyxType.statusStrong, color = Nyx.colors.accent)
        if (need.waits > 0) Text(pluralStringResource(R.plurals.council_things_wait, need.waits, need.waits), style = NyxType.small, color = Nyx.colors.muted)
    }
    if (entry.need != null) NyxButton(stringResource(R.string.council_look), onOpen, Modifier.fillMaxWidth(), ButtonLook.Tinted)
}

/** What it needs, or else how far it is. */
internal fun CouncilEntry.line(words: Words): String = when (val kind = need?.kind) {
    null -> phaseWord(phase, paused, closed, words)
    // The list has no title of the point.
    NeedKind.DECIDE -> words.text(R.string.council_need_decide)
    else -> needLine(kind, null, null, words)
}
