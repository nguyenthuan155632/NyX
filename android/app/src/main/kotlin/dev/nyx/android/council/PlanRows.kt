package dev.nyx.android.council

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.RailThreads
import dev.nyx.android.design.Thread
import dev.nyx.android.design.ThreadKnot
import dev.nyx.android.design.ThreadRail
import dev.nyx.android.link.CouncilRow
import dev.nyx.android.link.CouncilView
import dev.nyx.android.words.rememberWords

/** How many settled points may stand there before they are folded. */
private const val FOLDS_OVER = 3

/**
 * How it stands: one sentence, and the points beside the two threads. Settled ones are folded when there are many, except
 * for those that are [news]. [chosen] is open beside it.
 */
@Composable
internal fun PlanCard(view: CouncilView, news: List<String>, chosen: String?, onOpen: (String) -> Unit, modifier: Modifier = Modifier) {
    var all by rememberSaveable { mutableStateOf(false) }
    val quiet = view.rows.filter { it.settled && it.id !in news && it.id != chosen && it.sign != "+" }
    val folds = quiet.size > FOLDS_OVER
    val shown = if (folds && !all) view.rows - quiet.toSet() else view.rows
    val words = rememberWords()
    Column(modifier, Arrangement.spacedBy(6.dp)) {
        Column(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(2.dp)) {
            Text(view.sentence(words), style = NyxType.cardTitle)
            val plan = when {
                view.plan.n == 0 -> null
                view.plan.holds -> R.string.council_plan_holds
                else -> R.string.council_plan_waits
            }
            if (plan != null) Text(stringResource(plan, view.plan.name), style = NyxType.small, color = Nyx.colors.muted)
        }
        if (view.rows.isEmpty() && view.talk == 0) return@Column
        ListCard {
            shown.forEachIndexed { at, row ->
                PointRow(row, ThreadKnot(Thread.of(row.sign), at == 0, at == shown.lastIndex), row.id in news, row.id == chosen) { onOpen(row.id) }
            }
            if (folds) {
                val label = if (all) stringResource(R.string.council_fold) else pluralStringResource(R.plurals.council_unfold, quiet.size, quiet.size)
                QuietButton(label, { all = !all }, Modifier.padding(start = 12.dp))
            }
            val missing = view.of - view.rows.size
            if (missing > 0) Text(pluralStringResource(R.plurals.council_rows_cut, missing, missing), Modifier.padding(16.dp, 8.dp), style = NyxType.small, color = Nyx.colors.muted)
            if (view.talk > 0) TalkRow(view.talk, chosen == "") { onOpen("") }
        }
    }
}

@Composable
private fun PointRow(row: CouncilRow, knot: ThreadKnot, isNews: Boolean, chosen: Boolean, onOpen: () -> Unit) {
    val colors = Nyx.colors
    val new = stringResource(R.string.council_new)
    Row(
        Modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .then(if (chosen) Modifier.background(colors.tint) else Modifier)
            .clickable(role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { selected = chosen }
            .heightIn(min = 60.dp)
            .padding(start = 10.dp, end = 16.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        ThreadRail(knot)
        Column(Modifier.weight(1f).padding(vertical = 8.dp), Arrangement.spacedBy(1.dp)) {
            Text(row.title, style = NyxType.listTitle)
            if (!row.text.isNullOrBlank()) Text(row.text, style = NyxType.listNote, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(row.word, style = NyxType.smallStrong, color = if (row.settled) colors.muted else colors.accent)
        }
        if (isNews) Box(Modifier.size(9.dp).background(colors.accent, CircleShape).semantics { contentDescription = new })
    }
}

@Composable
private fun TalkRow(turns: Int, chosen: Boolean, onOpen: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .then(if (chosen) Modifier.background(Nyx.colors.tint) else Modifier)
        .clickable(role = Role.Button, onClick = onOpen)
        .heightIn(min = 52.dp)
        .padding(start = 10.dp + RailThreads + 12.dp, end = 16.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Text(stringResource(R.string.council_open_talk), Modifier.weight(1f), style = NyxType.listTitle)
    Text("$turns", style = NyxType.small, color = Nyx.colors.muted)
}
