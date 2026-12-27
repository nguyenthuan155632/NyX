package dev.nyx.android.findings

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.markdown.Words
import dev.nyx.android.agent.markdown.parseInline
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.FilterRow
import dev.nyx.android.diff.bones
import dev.nyx.android.diff.cardRow
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Review
import dev.nyx.android.words.rememberWords

/** The reviews with their findings. [selected] is the one shown beside the list, if there is one. */
@Composable
fun FindingList(
    model: FindingsModel,
    reviews: List<Review>,
    now: Long,
    online: Boolean,
    selected: String?,
    list: LazyListState,
    bottom: Dp,
    modifier: Modifier = Modifier,
) {
    val words = rememberWords()
    val filters = filters(reviews, words)
    val filter = model.filter.takeIf { chosen -> filters.any { it.first == chosen } }
    LazyColumn(
        modifier.alpha(if (online) 1f else 0.6f),
        state = list,
        contentPadding = PaddingValues(top = 4.dp, bottom = 16.dp + bottom),
    ) {
        val running = reviews.filter { it.state == Review.State.Running }
        itemsIndexed(running, key = { _, it -> "running ${it.id}" }, contentType = { _, _ -> "running" }) { _, it ->
            RunningCard(it, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 14.dp))
        }
        if (reviews.all { it.findings.isEmpty() }) {
            item { FindingBones(Modifier.padding(horizontal = 16.dp)) }
        } else {
            item(key = "filters") { FilterRow(filters, filter) { model.filter = it } }
            for (review in filtered(reviews, filter)) review(review, now, online, selected, model)
            // One that runs brings its findings first.
            if (running.isEmpty()) item(key = "ask", contentType = "ask") {
                NyxButton(
                    stringResource(R.string.review_ask),
                    model::askReview,
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 20.dp),
                    ButtonLook.Outlined,
                    enabled = online,
                )
            }
        }
    }
}

private fun LazyListScope.review(
    review: Review,
    now: Long,
    online: Boolean,
    selected: String?,
    model: FindingsModel,
) {
    item(key = "review ${review.id}", contentType = "review") {
        Row(
            Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(review.title, Modifier.semantics { heading() }, style = DiffType.groupTitle)
                Text(reviewNote(review, now, rememberWords()), style = NyxType.small, color = Nyx.colors.muted)
            }
            if (review.state == Review.State.Stopped) {
                QuietButton(
                    stringResource(R.string.review_continue_short),
                    { model.continueReview(review) },
                    enabled = online,
                )
            }
        }
    }
    val last = review.findings.lastIndex
    itemsIndexed(review.findings, key = { _, it -> "${review.id} ${it.id}" }, contentType = { _, _ -> "finding" }) { index, finding ->
        FindingRow(finding, index == 0, index == last, finding.id == selected) { model.open(finding) }
    }
}

@Composable
private fun FindingRow(finding: Finding, first: Boolean, last: Boolean, selected: Boolean, onOpen: () -> Unit) {
    val colors = Nyx.colors
    val top = if (first) 19.dp else 0.dp
    val end = if (last) 19.dp else 0.dp
    Column(
        Modifier
            .padding(horizontal = 16.dp)
            .cardRow(first, last)
            .padding(top = if (first) 1.dp else 0.dp, bottom = if (last) 1.dp else 0.dp, start = 1.dp, end = 1.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(top, top, end, end))
                .background(if (selected) colors.sunken else colors.card)
                .clickable(onClick = onOpen)
                .semantics { this.selected = selected }
                .padding(start = 16.dp, end = 14.dp)
                .padding(top = if (first) 16.dp else 14.dp, bottom = if (last) 16.dp else 14.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(7.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SeverityChip(finding.severity)
                    // Open goes without saying.
                    if (finding.standing != Standing.Open) StandingChip(finding)
                }
                Words(
                    remember(finding.title) { parseInline(finding.title) },
                    DiffType.rowTitle,
                    if (finding.standing.isQuiet) colors.muted else colors.ink,
                )
                Text(
                    finding.place,
                    style = NyxType.path,
                    color = colors.muted,
                    maxLines = 1,
                    overflow = TextOverflow.StartEllipsis,
                )
            }
            GlyphIcon(Glyphs.Forward, 17.dp, colors.muted, Modifier.padding(top = 26.dp))
        }
        if (!last) Divider(Modifier.padding(start = 16.dp, end = 14.dp))
    }
}

@Composable
private fun RunningCard(review: Review, modifier: Modifier) {
    val words = rememberWords()
    val colors = Nyx.colors
    Row(
        modifier
            .fillMaxWidth()
            .background(Nyx.colors.busySoft, RoundedCornerShape(18.dp))
            .padding(horizontal = 16.dp, vertical = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.Working, 22.dp, colors.busy)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(reviewing(review, words), style = DiffType.groupTitle)
            Text(
                listOfNotNull(review.subject, progress(review, words)).joinToString(),
                style = NyxType.rowText,
                color = colors.muted,
            )
        }
    }
}

/** Three findings that are not there yet. */
@Composable
fun FindingBones(modifier: Modifier = Modifier) {
    NyxCard(modifier.bones(stringResource(R.string.findings_reading)), spacing = 16.dp) {
        listOf(0.82f, 0.7f, 0.58f).forEachIndexed { index, share ->
            if (index > 0) Divider()
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(9.dp)) {
                SkeletonBar(22.dp, Modifier.width(56.dp), corner = 8.dp)
                SkeletonBar(15.dp, Modifier.fillMaxWidth(share))
                SkeletonBar(12.dp, Modifier.fillMaxWidth(0.52f))
            }
        }
    }
}
