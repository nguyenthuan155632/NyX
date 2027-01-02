package dev.nyx.android.council

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.design.SegmentedControl
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.described
import dev.nyx.android.design.dragEnds
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.design.windowShape
import dev.nyx.android.design.WindowShape
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter

/** Who gets what is written. */
sealed interface Receiver {
    data object Both : Receiver

    /** One seat, by its id. The other is not told. */
    data class One(val seat: String) : Receiver

    /** Each answers before it sees what the other says. */
    data object Sealed : Receiver
}

/** One point, or the talk about none, and what was said there. */
class PointView(
    /** Empty for the talk about nothing in particular. */
    val decision: String,
    val turns: Loaded<List<CouncilTurn>>,
    val more: Boolean,
    val readsOlder: Boolean,
    val draft: String,
    val to: Receiver,
    /** What was written here and has no answer. */
    val taps: List<CouncilTap>,
    val online: Boolean,
    val busy: Boolean,
)

class PointActions(
    val write: (String) -> Unit,
    val choose: (Receiver) -> Unit,
    val send: () -> Unit,
    val readOlder: () -> Unit,
    val readAgain: () -> Unit,
    val openEvidence: (String) -> Unit,
    /** To all of its words, and what can be decided. */
    val openDecision: (String) -> Unit,
    val taps: TapActions,
)

/** The discussion, with its newest turn just over the field. */
@Composable
internal fun PointPane(council: CouncilView, view: PointView, actions: PointActions, around: Around, modifier: Modifier = Modifier) {
    val typing = rememberTyping()
    val row = council.row(view.decision)
    // There is little height on a phone on its side: there the point scrolls with the rest.
    val pinned = windowShape() != WindowShape.Low
    Column(modifier.fillMaxSize().imePadding().restsHere(typing), horizontalAlignment = Alignment.CenterHorizontally) {
        if (pinned && row != null) PointHead(council, view.decision, actions, Modifier.widthIn(max = CouncilWidth).padding(start = 16.dp, end = 16.dp, bottom = 8.dp))
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            when (val turns = view.turns) {
                is Loaded.Ready -> if (turns.value.isEmpty() && view.taps.isEmpty()) {
                    EmptyState(Glyphs.Chat, stringResource(R.string.council_nothing_said), stringResource(R.string.council_nothing_said_text), tone = Tone.Quiet, bottom = 0.dp)
                } else {
                    Turns(council, view, turns.value, actions, Modifier.widthIn(max = CouncilWidth).dragEnds(typing), head = !pinned && row != null)
                }
                is Loaded.Failed -> EmptyState(Glyphs.Risk, stringResource(R.string.council_talk_unreadable), turns.message, tone = Tone.Problem, bottom = 0.dp) {
                    NyxButton(stringResource(R.string.try_again), actions.readAgain, Modifier.fillMaxWidth(), ButtonLook.Outlined)
                }
                Loaded.Loading -> Column(Modifier.padding(16.dp).described(stringResource(R.string.council_reading)), Arrangement.spacedBy(16.dp)) {
                    repeat(3) { SkeletonBar(14.dp, Modifier.fillMaxWidth()) }
                }
            }
        }
        if (!council.closed) {
            val showsReceivers = typing.inField || view.draft.isNotEmpty() || view.to != Receiver.Both
            Column(
                Modifier.widthIn(max = CouncilWidth).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 12.dp + around.bottom),
                Arrangement.spacedBy(8.dp),
            ) {
                if (showsReceivers) Receivers(council, view.to, actions.choose)
                ReplyField(
                    view.draft,
                    actions.write,
                    view.to.placeholder(council),
                    ReplyLabels(view.to.placeholder(council), "", stringResource(R.string.council_send)),
                    actions.send,
                    // What is written stays there without a link.
                    canSend = view.draft.isNotBlank() && view.online && !view.busy,
                    typing = typing,
                )
            }
        }
    }
}

@Composable
private fun Receiver.placeholder(council: CouncilView): String = when (this) {
    Receiver.Both -> stringResource(R.string.council_to_both)
    is Receiver.One -> stringResource(R.string.council_to_one, council.seat(seat)?.name.orEmpty())
    Receiver.Sealed -> stringResource(R.string.council_to_sealed)
}

@Composable
private fun Receivers(council: CouncilView, to: Receiver, choose: (Receiver) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val present = council.seats.filter { !it.isGone }
    val note = when (to) {
        Receiver.Both -> null
        is Receiver.One -> council.seats.find { it.id != to.seat }?.let { stringResource(R.string.council_not_told, it.name) }
        Receiver.Sealed -> stringResource(R.string.council_sealed_note)
    }
    if (note != null) Text(note, Modifier.padding(horizontal = 4.dp), style = NyxType.small, color = Nyx.colors.muted)
    val both = stringResource(R.string.council_both)
    val sealed = stringResource(R.string.council_sealed)
    Row(Modifier.horizontalScroll(rememberScrollState())) {
        SegmentedControl(listOf(Receiver.Both) + present.map { Receiver.One(it.id) } + Receiver.Sealed, to, choose, narrow = true) {
            when (it) {
                Receiver.Both -> both
                is Receiver.One -> council.seat(it.seat)?.name.orEmpty()
                Receiver.Sealed -> sealed
            }
        }
    }
}

/** The beginning of the wording in force, and the way to the rest. */
@Composable
private fun PointHead(council: CouncilView, decision: String, actions: PointActions, modifier: Modifier) {
    val row = council.row(decision) ?: return
    NyxCard(modifier.fillMaxWidth(), spacing = 8.dp, padding = 12.dp) {
        Text(row.title, Modifier.semantics { heading() }, style = NyxType.cardTitle)
        Text(row.word, style = NyxType.smallStrong, color = if (row.settled) Nyx.colors.muted else Nyx.colors.accent)
        if (!row.text.isNullOrBlank()) Text(row.text, style = NyxType.note, maxLines = 2, overflow = TextOverflow.Ellipsis)
        val asks = council.needs.any { it.urgent && it.on == decision }
        NyxButton(
            stringResource(if (asks) R.string.council_go_decide else R.string.council_go_all),
            { actions.openDecision(decision) },
            Modifier.fillMaxWidth(),
            if (asks) ButtonLook.Primary else ButtonLook.Neutral,
            ButtonSize.Small,
        )
    }
}

@Composable
private fun Turns(council: CouncilView, view: PointView, turns: List<CouncilTurn>, actions: PointActions, modifier: Modifier, head: Boolean) {
    val list = rememberLazyListState()
    val readOlder by rememberUpdatedState(actions.readOlder)
    LaunchedEffect(list, view.more, turns.size) {
        if (!view.more) return@LaunchedEffect
        snapshotFlow { (list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= list.layoutInfo.totalItemsCount - NEAR }.distinctUntilChanged().filter { it }.collect { readOlder() }
    }
    // From the bottom up: the newest is where the list begins.
    LazyColumn(
        modifier.fillMaxSize(),
        list,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        reverseLayout = true,
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.Bottom),
    ) {
        items(view.taps.asReversed(), key = { it.op }) { TapCard(it, council, view.online, view.busy, actions.taps) }
        items(turns.asReversed(), key = { it.id }, contentType = { "turn" }) { TurnRow(council, it, actions) }
        if (view.more) item(key = "older") {
            if (view.readsOlder || view.online) SkeletonBar(14.dp, Modifier.fillMaxWidth().described(stringResource(R.string.council_reading_older)))
            else Text(stringResource(R.string.council_older_away), style = NyxType.small, color = Nyx.colors.muted)
        }
        if (head) item(key = "head") { PointHead(council, view.decision, actions, Modifier) }
    }
}

/** So near to the oldest that is there more of them are read. */
private const val NEAR = 4
