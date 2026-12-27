package dev.nyx.android.findings

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.diff.PageLayout
import dev.nyx.android.diff.PassingNote
import dev.nyx.android.diff.pageLayout
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Review
import dev.nyx.android.link.WhileShown
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.rememberWords

/** Where a page leads that is not its own to decide. */
class PageActions(
    val retry: () -> Unit,
    /** Back to the workspace, from a page that hides the destinations. */
    val leave: () -> Unit,
    /** Whether the page has the screen for itself, without the destinations. */
    val fillScreen: (Boolean) -> Unit,
)

/** The findings of the reviews. [online] is false while the link is down: then all can be read and nothing said. */
@Composable
fun FindingsScreen(model: FindingsModel, now: Long, online: Boolean, bottom: Dp, actions: PageActions) {
    WhileShown(model.shown)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = pageLayout(maxWidth, maxHeight)
        val width = maxWidth
        val read = model.reviews
        val reviews = read.valueOrNull().orEmpty()
        val connected = online && (read as? Loaded.Ready)?.stale != true
        val open = model.open
        val list = rememberLazyListState()
        val stopped = reviews.firstOrNull()?.takeIf { it.state == Review.State.Stopped && it.id !in model.seen }
        val isList = stopped == null && reviews.any { it.findings.isNotEmpty() || it.state == Review.State.Running }
        val fill = layout == PageLayout.Low || layout == PageLayout.One && open != null
        LaunchedEffect(fill) { actions.fillScreen(fill) }
        BackHandler(model.showsRepair || layout == PageLayout.One && open != null) {
            if (model.showsRepair) model.hideRepair() else model.close()
        }

        val offline: @Composable () -> Unit = { if (!connected) OfflineBanner(model.reviews is Loaded.Ready, actions.retry) }
        val listPage: @Composable (Modifier, String?) -> Unit = { modifier, selected ->
            Column(modifier) {
                Title(layout, actions.leave)
                offline()
                if (isList) {
                    FindingList(model, reviews, now, connected, selected, list, bottom, Modifier.fillMaxSize())
                } else {
                    WithoutList(model, stopped, connected)
                }
            }
        }

        if (layout == PageLayout.One) {
            AnimatedContent(
                open,
                transitionSpec = { fadeIn(tween(180)) togetherWith fadeOut(tween(120)) },
                contentKey = { it?.id },
                label = "finding",
            ) { shown ->
                if (shown == null) {
                    listPage(Modifier.fillMaxSize(), null)
                } else {
                    Detail(model, shown, now, connected, bottom, model::close, offline)
                }
            }
        } else {
            val first = reviews.firstNotNullOfOrNull { it.sorted().firstOrNull() }
            LaunchedEffect(open == null, first, isList) { if (open == null && first != null && isList) model.open(first) }
            Row(Modifier.fillMaxSize()) {
                listPage(if (isList) Modifier.width(layout.listWidth(width)) else Modifier.weight(1f), open?.id)
                if (isList) {
                    Box(Modifier.width(1.dp).fillMaxHeight().background(Nyx.colors.line))
                    Box(Modifier.weight(1f)) { open?.let { Detail(model, it, now, connected, bottom, null) } }
                }
            }
        }
        PassingNote(
            model.note?.text(rememberWords()),
            { model.note = null },
            Modifier.align(Alignment.BottomCenter).padding(bottom = bottom),
        )
    }
    AskIfAsked(model, online)
}

/** The sheet of [FindingsModel.asking], for every page that has findings on it. */
@Composable
fun AskIfAsked(model: FindingsModel, online: Boolean) {
    model.asking?.let { asked ->
        AskSheet(asked, online, onSend = { agent, note -> model.send(asked, agent, note) }, model::stopAsking)
    }
}

@Composable
private fun Detail(
    model: FindingsModel,
    finding: Finding,
    now: Long,
    online: Boolean,
    bottom: Dp,
    onBack: (() -> Unit)?,
    offline: @Composable () -> Unit = {},
) {
    val repair = model.repair
    if (repair != null && model.showsRepair) {
        RepairPage(finding, repair, bottom, model::hideRepair)
    } else {
        FindingPage(model, finding, now, online, bottom, onBack, offline)
    }
}

@Composable
private fun OfflineBanner(read: Boolean, onRetry: () -> Unit) =
    Banner(
        stringResource(if (read) R.string.findings_offline else R.string.home_offline),
        Glyphs.Offline,
        Tone.Problem,
        UnderBar,
        stringResource(R.string.retry),
        onRetry,
    )

@Composable
private fun Title(layout: PageLayout, onLeave: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(
            start = if (layout == PageLayout.Low) 6.dp else 20.dp,
            end = 20.dp,
            top = 8.dp,
            bottom = if (layout == PageLayout.Low) 4.dp else 10.dp,
        ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (layout == PageLayout.Low) GlyphButton(Glyphs.Back, stringResource(R.string.back), onLeave)
        Text(
            stringResource(R.string.main_findings),
            Modifier.semantics { heading() },
            style = when (layout) {
                PageLayout.One -> NyxType.headline
                PageLayout.Low -> NyxType.question
                PageLayout.Roomy -> NyxType.title
            },
        )
    }
}

/** What stands in place of the list: nothing yet, nothing at all, or a review that did not finish. */
@Composable
private fun WithoutList(model: FindingsModel, stopped: Review?, online: Boolean) {
    when (val read = model.reviews) {
        Loaded.Loading -> if (!online) {
            EmptyState(Glyphs.Offline, stringResource(R.string.changes_unread), stringResource(R.string.findings_unread_text), tone = Tone.Quiet)
        } else FindingBones(Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
        is Loaded.Failed ->
            EmptyState(
                Glyphs.Refresh,
                stringResource(R.string.findings_unreadable),
                read.message.ifEmpty { stringResource(R.string.mac_could_not) },
                tone = Tone.Problem,
            ) {
                NyxButton(stringResource(R.string.try_again), model::refresh, Modifier.fillMaxWidth(), enabled = online)
            }
        is Loaded.Ready -> if (stopped != null) {
            val whole = Modifier.fillMaxWidth()
            EmptyState(
                Glyphs.Refresh,
                stringResource(R.string.review_stopped),
                stoppedNote(stopped, rememberWords()),
                tone = Tone.Problem,
            ) {
                NyxButton(stringResource(R.string.review_continue), { model.continueReview(stopped) }, whole, enabled = online)
                NyxButton(stringResource(R.string.review_see), { model.see(stopped) }, whole, ButtonLook.Outlined)
            }
        } else {
            EmptyState(
                Glyphs.Findings,
                stringResource(R.string.findings_none),
                stringResource(R.string.findings_none_text),
                tone = Tone.Finished,
            ) {
                NyxButton(stringResource(R.string.review_ask), model::askReview, Modifier.fillMaxWidth(), enabled = online)
            }
        }
    }
}
