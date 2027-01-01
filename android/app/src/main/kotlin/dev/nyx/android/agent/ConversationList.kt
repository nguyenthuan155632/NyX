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
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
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
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.PictureRow
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.steps.LiveStep
import dev.nyx.android.agent.steps.StepGroup
import dev.nyx.android.agent.sub.ReportButton
import dev.nyx.android.agent.sub.SubAgentGroup
import dev.nyx.android.agent.sub.TeamLook
import dev.nyx.android.attach.Echo
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.described
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.SubAgent
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** What stands at the end of the conversation, below the last item. */
data class ConversationEnd(
    /** The question of the agent, while something else than its answers is in the panel. */
    val question: String? = null,
    val onQuestion: () -> Unit = {},
    val stopped: AgentStatus.Stopped? = null,
    /** The pane is no longer there, so there is nothing to start again or to look at. */
    val closed: Boolean = false,
    val onTerminal: () -> Unit = {},
    val onRestart: () -> Unit = {},
    /** To what a subagent found. */
    val onReport: (() -> Unit)? = null,
)

/**
 * How far what was sent from here is, by its name in the conversation, and the way back into the field. [said] is another
 * number each time something is sent.
 */
class EchoLook(val states: Map<String, Echo.State> = emptyMap(), val said: Int = 0, val onTakeBack: (id: String) -> Unit = {})

/** What a tap or a held finger in the conversation opens. */
class ConversationTaps(
    val step: (AgentItem.Step) -> Unit,
    val picture: (Shot) -> Unit,
    val message: (id: String) -> Unit,
    /** What the person pointed at in the prompt with this id. */
    val pointed: (id: String, at: Int) -> Unit,
    /** The conversation of the subagent that this step started. */
    val agent: (AgentItem.Step) -> Unit = {},
    /** What the agent thought, or the rest of a notice. */
    val note: (id: String) -> Unit = {},
)

/**
 * The conversation, oldest first. It keeps to its end while the person is there. [bottom] is what lies over it. It is
 * asked while measuring, as it changes with every frame in which the keyboard moves.
 */
@Composable
fun ConversationList(
    agent: String,
    items: List<AgentItem>,
    working: AgentStatus.Working?,
    online: Boolean,
    pictures: Pictures,
    bottom: () -> Dp,
    end: ConversationEnd,
    taps: ConversationTaps,
    onOlder: () -> Unit,
    readingOlder: Boolean,
    modifier: Modifier = Modifier,
    /** Unix seconds, from which on the time of the subagents runs. */
    now: Long = System.currentTimeMillis() / 1000,
    /** The step whose subagent asks. */
    asking: String? = null,
    /** The step to go to, once. */
    jump: String? = null,
    onJumped: () -> Unit = {},
    echoes: EchoLook = EchoLook(),
    /** Whether a row of subagents that work is in view. */
    onTeamSeen: (Boolean) -> Unit = {},
) {
    var open by rememberSaveable { mutableStateOf(emptyList<String>()) }
    val shown = rememberLines(items)
    val lines = shown.lines
    val (list, follow) = rememberFollow(shown.items, working?.activity, listOf(end.question, end.stopped, working != null, echoes.states.values.filterIsInstance<Echo.State.Unsure>()))
    val scope = rememberCoroutineScope()
    val over = with(LocalDensity.current) { 32.dp.roundToPx() }

    // Each time what was the first item comes near the top, whatever is before it is read.
    val readOlder by rememberUpdatedState(onOlder)
    LaunchedEffect(list, items.firstOrNull()?.id, online) {
        if (!online) return@LaunchedEffect
        snapshotFlow { list.layoutInfo.totalItemsCount > 0 && list.firstVisibleItemIndex <= NEAR_THE_TOP }.first { it }
        readOlder()
    }

    // What was unfolded near the bottom comes up from below.
    var opened by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(opened) { opened?.let { list.reveal(it) } }

    val currentLines by rememberUpdatedState(lines)
    val onSeen by rememberUpdatedState(onTeamSeen)
    LaunchedEffect(list) {
        snapshotFlow {
            val atWork = currentLines.filter { line -> line.members.any { it.agent?.state == SubAgent.State.Running } }.mapTo(HashSet<Any>()) { it.key }
            val info = list.layoutInfo
            // Nothing was laid out yet.
            if (info.totalItemsCount == 0) return@snapshotFlow null
            val end = info.viewportEndOffset - info.afterContentPadding
            info.visibleItemsInfo.any { it.key in atWork && minOf(it.offset + it.size, end) - maxOf(it.offset, 0) >= minOf(it.size, over) }
        }.filterNotNull().distinctUntilChanged().collect { onSeen(it) }
    }
    LaunchedEffect(jump) {
        if (jump == null) return@LaunchedEffect
        val at = currentLines.indexOfFirst { it.members.any { step -> step.id == jump } }
        if (at >= 0) {
            follow.letGo()
            val line = currentLines[at]
            if (line.key !in open) open = open + line.key
            // A little below the bar at the top, where the last lines fade.
            list.animateScrollToItem(at, -over)
            list.revealRow(line.key, line.members.indexOfFirst { it.id == jump } + 1, line.members.size + 1)
        }
        onJumped()
    }

    // Whoever says something wants to see it, and what comes of it, wherever they had been reading. What is typed at the Mac or
    // on another phone, and what goes from the end again, moves nobody who reads.
    var seenSaid by remember { mutableIntStateOf(echoes.said) }
    LaunchedEffect(echoes.said) {
        if (echoes.said != seenSaid) follow.toEnd(list, animated = true)
        seenSaid = echoes.said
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

    val currentItems by rememberUpdatedState(items)
    val answer = remember { { id: String -> (currentItems.find { it.id == id } as? AgentItem.Message)?.markdown.orEmpty() } }
    val currentBottom by rememberUpdatedState(bottom)
    val around = remember { Room(Space.s20, Space.s8) { currentBottom() + Space.s16 } }
    val aboveBottom = remember { Room(Space.s12, 0.dp) { currentBottom() } }
    val currentToggle by rememberUpdatedState(::toggle)
    val onToggle = remember { { key: String -> currentToggle(key) } }

    Box(modifier) {
        LazyColumn(Modifier.fillMaxSize().fadesUnderTheBar(list, Nyx.colors.background), state = list, contentPadding = around) {
            items(lines, key = { it.key }, contentType = { it.kind }) { line ->
                InColumn(below = line.space) {
                    when (val content = line.content) {
                        is Line.Content.Part -> Part(content, answer, taps.message)
                        is Line.Content.Whole -> Whole(content.entry, line.key in open, pictures, online, TeamLook(now, online, end.closed, asking), taps, echoes, onToggle)
                    }
                }
            }
            val space = if (items.isEmpty()) 0.dp else Space.s16
            working?.let {
                // It goes on from the steps above it.
                extra("activity", goesOn(items.lastOrNull(), space)) { LiveStep(it.activity) }
            }
            end.question?.let { question -> extra("question", space) { QuestionStrip(question, end.onQuestion) } }
            end.stopped?.let { extra("stopped", space) { StoppedCard(agent, it, end.onTerminal, end.onRestart) } }
            end.onReport?.let { extra("report", space) { ReportButton(it) } }
            if (end.closed) extra("closed", space) { ClosedCard(agent) }
        }
        AnimatedVisibility(readingOlder, Modifier.align(Alignment.TopCenter).padding(top = Space.s8), enter = fadeIn(), exit = fadeOut()) {
            ReadingOlder()
        }
        // The conversation ends above the button instead of running on under it.
        AnimatedVisibility(
            !follow.pinned && follow.isAway,
            Modifier.align(Alignment.BottomCenter).fillMaxWidth(),
            enter = fadeIn(),
            exit = fadeOut(),
        ) {
            Box(Modifier.fadesUp(Nyx.colors.background).padding(top = Space.s16).padding(aboveBottom), contentAlignment = Alignment.BottomCenter) {
                Box(Modifier.widthIn(max = ReadingWidth).fillMaxWidth()) {
                    ToLatest(hasNews(items, follow.lastRead), Modifier.align(Alignment.CenterEnd)) { scope.launch { follow.toEnd(list, animated = true) } }
                }
            }
        }
    }
}

/** What has scrolled past the top fades out there instead of ending in the middle of a line. */
private fun Modifier.fadesUnderTheBar(list: LazyListState, ground: Color) = drawWithCache {
    val height = 20.dp.toPx()
    val fade = Brush.verticalGradient(listOf(ground, ground.copy(alpha = 0f)), endY = height)
    onDrawWithContent {
        drawContent()
        if (list.canScrollBackward) drawRect(fade, size = size.copy(height = height))
    }
}

/** How many rows from the top it is that earlier messages are asked for. */
private const val NEAR_THE_TOP = 6

/** Room at the [sides], the [top] and the [bottom], which is asked for while measuring. */
@Stable
private class Room(private val sides: Dp, private val top: Dp, private val bottom: () -> Dp) : PaddingValues {
    override fun calculateLeftPadding(layoutDirection: LayoutDirection) = sides
    override fun calculateRightPadding(layoutDirection: LayoutDirection) = sides
    override fun calculateTopPadding() = top
    override fun calculateBottomPadding() = bottom()
}

@Composable
private fun Whole(
    entry: Entry,
    open: Boolean,
    pictures: Pictures,
    online: Boolean,
    team: TeamLook,
    taps: ConversationTaps,
    echoes: EchoLook,
    onToggle: (String) -> Unit,
) = when (entry) {
    is Entry.Said -> Said(entry, pictures, online, echoes.states[entry.key], { echoes.onTakeBack(entry.key) }, taps.picture, { taps.pointed(entry.prompt.id, it) }) { taps.message(entry.prompt.id) }
    is Entry.Steps -> Column {
        StepGroup(entry.work, open, { onToggle(entry.key) }, taps.step) { taps.note(it.id) }
        if (entry.shots.isNotEmpty()) {
            PictureRow(entry.shots, pictures, online, taps.picture, Modifier.padding(top = Space.s4, bottom = Space.s8))
        }
    }
    is Entry.Agents -> SubAgentGroup(entry.steps, open, team, { onToggle(entry.key) }, taps.agent)
    is Entry.Noted -> NoticeLine(entry.notice) { taps.note(entry.notice.id) }
    is Entry.Answer -> Unit
}

/** Above what it does now: nothing below a line of steps, which has room of its own. */
private val Line.members: List<AgentItem.Step> get() = ((content as? Line.Content.Whole)?.entry as? Entry.Agents)?.steps.orEmpty()

private fun goesOn(last: AgentItem?, space: Dp): Dp = when {
    last is AgentItem.Thought -> 0.dp
    last is AgentItem.Notice -> Space.s8
    last !is AgentItem.Step -> space
    last.agent != null -> Space.s8
    else -> 0.dp
}

private fun LazyListScope.extra(key: String, space: Dp, content: @Composable () -> Unit) =
    item(key = "end $key", contentType = key) { InColumn(above = space, content = content) }

/** One row, no wider than reads well. */
@Composable
private fun InColumn(above: Dp = 0.dp, below: Dp = 0.dp, content: @Composable () -> Unit) =
    Box(Modifier.fillMaxWidth().padding(top = above, bottom = below), contentAlignment = Alignment.TopCenter) {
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
private fun ToLatest(news: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = Nyx.colors
    Box(modifier) {
        RoundButton(
            Glyphs.ToBottom,
            stringResource(if (news) R.string.agent_new_messages else R.string.agent_to_latest),
            onClick,
            Modifier.border(1.dp, colors.line, CircleShape),
            size = Space.touch,
            icon = 20.dp,
            fill = colors.card,
        )
        if (news) {
            Box(Modifier.align(Alignment.TopEnd).size(14.dp).background(colors.background, CircleShape).padding(2.dp).background(colors.accent, CircleShape))
        }
    }
}
