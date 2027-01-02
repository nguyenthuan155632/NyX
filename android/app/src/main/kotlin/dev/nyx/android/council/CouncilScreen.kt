package dev.nyx.android.council

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Tone
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.words.rememberWords

/** What the page of a Council shows. */
class CouncilPageView(
    val around: Around,
    val council: Loaded<CouncilView>,
    val taps: List<CouncilTap>,
    /** The points that stand another way than when they were looked at last. */
    val news: List<String>,
    val busy: Boolean,
    val said: String?,
)

/** The widest that text and cards get. */
internal val CouncilWidth = 680.dp

/**
 * One Council: first what needs the person, then how it stands, then who does what. Where there is room for two columns
 * [beside] draws the point [chosen] in the second.
 */
@Composable
fun CouncilScreen(view: CouncilPageView, actions: CouncilActions, hush: () -> Unit, chosen: String? = null, beside: (@Composable (CouncilView) -> Unit)? = null) =
    CouncilFrame(stringResource(R.string.council_title), view.around, view.council, view.said, hush) { council ->
        if (beside == null) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) { Overview(view, council, actions, null, Modifier.widthIn(max = CouncilWidth)) }
            return@CouncilFrame BottomButtons(view, council, actions)
        }
        Row(Modifier.weight(1f).fillMaxWidth()) {
            Column(Modifier.weight(0.45f).fillMaxHeight()) {
                Overview(view, council, actions, chosen, Modifier.weight(1f))
                BottomButtons(view, council, actions)
            }
            Box(Modifier.weight(0.55f).fillMaxHeight()) { beside(council) }
        }
    }

@Composable
private fun Overview(view: CouncilPageView, council: CouncilView, actions: CouncilActions, chosen: String?, modifier: Modifier) = LazyColumn(
    modifier.fillMaxWidth(),
    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp),
    verticalArrangement = Arrangement.spacedBy(16.dp),
) {
    val can = view.around.online && !view.busy
    item(key = "head") { Head(view, council) }
    notes(view, council)
    items(view.taps.size, key = { view.taps[it].op }) { TapCard(view.taps[it], council, view.around.online, view.busy, actions.taps) }
    val first = council.needs.firstOrNull { it.urgent }
    if (first != null) item(key = "need") { NeedCard(council, first, council.needs.count { it.urgent }, can, actions) }
    item(key = "plan") { PlanCard(council, view.news, chosen, actions.openPoint) }
    val others = council.needs.filter { it !== first }
    if (others.isNotEmpty()) item(key = "others") { OtherNeeds(council, others, can, actions) }
    if (council.seats.isNotEmpty()) item(key = "seats") { SeatsCard(council) }
    if (council.tasks.isNotEmpty()) item(key = "tasks") { TasksCard(council) }
    if (council.branches.isNotEmpty() || council.inBranch != null) item(key = "branches") { BranchesCard(council, actions.openBranch) }
}

@Composable
private fun Head(view: CouncilPageView, council: CouncilView) = Column(Modifier.padding(horizontal = 4.dp), Arrangement.spacedBy(4.dp)) {
    Text(council.title, Modifier.semantics { heading() }, style = NyxType.question)
    Text(council.standing(rememberWords()), style = NyxType.status, color = Nyx.colors.muted)
    if (view.news.isNotEmpty()) Text(pluralStringResource(R.plurals.council_news, view.news.size, view.news.size), style = NyxType.smallStrong, color = Nyx.colors.onTint)
}

private fun LazyListScope.notes(view: CouncilPageView, council: CouncilView) {
    if (council.paused && !council.closed) item(key = "paused") { Banner(stringResource(R.string.council_is_paused), Glyphs.Info, Tone.Neutral) }
    if (council.frozen && !council.closed) item(key = "frozen") { Banner(stringResource(R.string.council_is_frozen), Glyphs.Info, Tone.Neutral) }
    if (council.budget.usedUp && !council.closed) item(key = "budget") { Banner(stringResource(R.string.council_used_up), Glyphs.Clock, Tone.Working) }
    // Rows that are missing are counted under the plan.
    if (council.cut.any { it != "rows" }) item(key = "cut") { Banner(stringResource(R.string.council_is_cut), Glyphs.Info, Tone.Working) }
    if (council.landed != null) item(key = "landed") { Banner(stringResource(R.string.council_has_landed), Glyphs.Done, Tone.Finished) }
}

@Composable
private fun ColumnScope.BottomButtons(view: CouncilPageView, council: CouncilView, actions: CouncilActions) {
    if (council.closed) return
    val can = view.around.online && !view.busy
    Row(
        Modifier.widthIn(max = CouncilWidth).fillMaxWidth().align(Alignment.CenterHorizontally).padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 12.dp + view.around.bottom),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        NyxButton(
            stringResource(if (council.paused) R.string.council_resume else R.string.council_pause),
            { actions.act(if (council.paused) CouncilDo.resume else CouncilDo.pause) },
            Modifier.weight(1f),
            ButtonLook.Outlined,
            enabled = can,
            inset = 10.dp,
        )
        NyxButton(stringResource(R.string.council_write_both), { actions.write(null) }, Modifier.weight(1.3f), ButtonLook.Tinted, inset = 10.dp)
        RoundButton(Glyphs.More, stringResource(R.string.council_more), actions.openMore)
    }
}
