package dev.nyx.android.agent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.PictureRow
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.steps.LiveStep
import dev.nyx.android.agent.steps.StepGroup
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.described
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.words.rememberWords
import java.time.LocalDate
import java.time.ZoneId
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** What stands at the end of the conversation, below the last item. */
class ConversationEnd(
    /** The question of the agent, while something else than its answers is in the panel. */
    val question: String? = null,
    val onQuestion: () -> Unit = {},
    val stopped: AgentStatus.Stopped? = null,
    val onTerminal: () -> Unit = {},
    val onRestart: () -> Unit = {},
)

/** What a tap or a held finger in the conversation opens. */
class ConversationTaps(
    val step: (AgentItem.Step) -> Unit,
    val picture: (Shot) -> Unit,
    val message: (AgentItem) -> Unit,
)

/** The conversation, oldest first. It keeps to its end while the person is there. [bottom] is what lies over it. */
@Composable
fun ConversationList(
    agent: String,
    items: List<AgentItem>,
    working: AgentStatus.Working?,
    online: Boolean,
    today: LocalDate,
    pictures: Pictures,
    bottom: Dp,
    end: ConversationEnd,
    taps: ConversationTaps,
    onOlder: () -> Unit,
    readingOlder: Boolean,
    modifier: Modifier = Modifier,
) {
    var open by rememberSaveable { mutableStateOf(emptyList<String>()) }
    val keys = remember { StepKeys() }
    val zone = remember { ZoneId.systemDefault() }
    val entries = remember(items, zone) { entriesOf(items, keys, zone) }
    val (list, follow) = rememberFollow(items, working?.activity, Triple(end.question, end.stopped, working != null))
    val scope = rememberCoroutineScope()

    // Each time what was the first item comes near the top, whatever is before it is read.
    val readOlder by rememberUpdatedState(onOlder)
    LaunchedEffect(list, items.firstOrNull()?.id, online) {
        if (!online) return@LaunchedEffect
        snapshotFlow { list.layoutInfo.totalItemsCount > 0 && list.firstVisibleItemIndex <= 2 }.first { it }
        readOlder()
    }

    // What was unfolded near the bottom comes up from below.
    var opened by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(opened) { opened?.let { list.reveal(it) } }

    // Whoever says something wants to see it, and what comes of it, wherever they had been reading.
    val said = items.lastOrNull { it is AgentItem.Prompt }?.id
    var seenSaid by remember { mutableStateOf(said) }
    LaunchedEffect(said) {
        if (said != null && seenSaid != null && said != seenSaid) follow.toEnd(list, animated = true)
        seenSaid = said
    }

    fun toggle(key: String) {
        if (key in open) {
            open = open - key
            opened = null
        } else {
            follow.letGo()
            open = open + key
            opened = key
        }
    }

    Box(modifier) {
        LazyColumn(
            Modifier.fillMaxSize(),
            state = list,
            contentPadding = PaddingValues(start = Space.s20, end = Space.s20, top = Space.s8, bottom = bottom + Space.s16),
        ) {
            itemsIndexed(entries, key = { _, entry -> entry.key }, contentType = { _, entry -> entry::class }) { index, entry ->
                Line(spaceAbove(entries.getOrNull(index - 1), entry)) {
                    when (entry) {
                        is Entry.Day -> DayLine(dayName(entry.date, today, rememberWords()))
                        is Entry.Said -> Said(entry, pictures, online, taps.picture) { taps.message(entry.prompt) }
                        is Entry.Answer -> Answer(entry.message.markdown) { taps.message(entry.message) }
                        is Entry.Steps -> Column {
                            StepGroup(entry.steps, entry.key in open, { toggle(entry.key) }, taps.step)
                            if (entry.shots.isNotEmpty()) {
                                PictureRow(entry.shots, pictures, online, taps.picture, Modifier.padding(top = Space.s4, bottom = Space.s8))
                            }
                        }
                    }
                }
            }
            val space = if (items.isEmpty()) 0.dp else Space.s16
            working?.let {
                // It goes on from the steps above it.
                extra("activity", if (entries.lastOrNull() is Entry.Steps) 0.dp else space) { LiveStep(it.activity) }
            }
            end.question?.let { question -> extra("question", space) { QuestionStrip(question, end.onQuestion) } }
            end.stopped?.let { extra("stopped", space) { StoppedCard(agent, it, end.onTerminal, end.onRestart) } }
        }
        AnimatedVisibility(readingOlder, Modifier.align(Alignment.TopCenter).padding(top = Space.s8), enter = fadeIn(), exit = fadeOut()) {
            ReadingOlder()
        }
        AnimatedVisibility(
            visible = !follow.pinned && follow.isAway,
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = bottom + Space.s4),
            enter = fadeIn(),
            exit = fadeOut(),
        ) { ToLatest(hasNews(items, follow.lastRead)) { scope.launch { follow.toEnd(list, animated = true) } } }
    }
}

/** Room around what the person said, less between what the agent did and said. */
private fun spaceAbove(above: Entry?, entry: Entry): Dp = when {
    above == null -> 0.dp
    above is Entry.Day || entry is Entry.Day -> Space.s16
    // The line of the steps has room of its own around its words.
    above is Entry.Said && entry is Entry.Steps -> Space.s8
    above is Entry.Said || entry is Entry.Said -> Space.s20
    else -> Space.s8
}

private fun LazyListScope.extra(key: String, space: Dp, content: @Composable () -> Unit) =
    item(key = "end $key", contentType = key) { Line(space, content) }

/** One row, no wider than reads well. */
@Composable
private fun Line(space: Dp, content: @Composable () -> Unit) =
    Box(Modifier.fillMaxWidth().padding(top = space), contentAlignment = Alignment.TopCenter) {
        Box(Modifier.widthIn(max = ReadingWidth).fillMaxWidth()) { content() }
    }

@Composable
private fun QuestionStrip(question: String, onClick: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .background(colors.tint)
            .clickable(onClickLabel = stringResource(R.string.agent_show_answers), role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.Waiting, 20.dp, colors.accent, onTop = colors.onAccent)
        Text(question, Modifier.weight(1f), style = AgentType.strip)
    }
}

@Composable
private fun DayLine(name: String) = Text(
    name,
    Modifier.fillMaxWidth().semantics { heading() },
    style = NyxType.tag,
    color = Nyx.colors.muted,
    textAlign = TextAlign.Center,
)

/** Earlier messages are on their way. */
@Composable
private fun ReadingOlder() {
    val color = Nyx.colors.muted
    val turn by rememberInfiniteTransition(label = "older")
        .animateFloat(0f, 360f, infiniteRepeatable(tween(1_000, easing = LinearEasing)), label = "turn")
    Canvas(Modifier.size(20.dp).described(stringResource(R.string.agent_reading_older))) {
        drawArc(color, turn, 270f, useCenter = false, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round))
    }
}

/** Back to the end, which the person has scrolled away from. A dot says that something came meanwhile. */
@Composable
private fun ToLatest(news: Boolean, onClick: () -> Unit) {
    val colors = Nyx.colors
    Box(Modifier.padding(Space.s4)) {
        RoundButton(
            Glyphs.ToBottom,
            stringResource(if (news) R.string.agent_new_messages else R.string.agent_to_latest),
            onClick,
            Modifier.shadow(6.dp, CircleShape).border(1.dp, colors.line, CircleShape),
            size = Space.touch,
            icon = 20.dp,
            fill = colors.card,
        )
        if (news) {
            Box(Modifier.align(Alignment.TopEnd).size(14.dp).background(colors.background, CircleShape).padding(2.dp).background(colors.accent, CircleShape))
        }
    }
}
