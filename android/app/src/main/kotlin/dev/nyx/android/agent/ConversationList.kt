package dev.nyx.android.agent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.markdown.MarkdownText
import dev.nyx.android.agent.steps.StepCard
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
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

/** The conversation, oldest first. It keeps to its end while the person is there. */
@Composable
fun ConversationList(
    agent: String,
    items: List<AgentItem>,
    working: AgentStatus.Working?,
    online: Boolean,
    gap: Dp,
    bottom: Dp,
    end: ConversationEnd,
    onDetail: (id: String) -> Unit,
    onOlder: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var open by rememberSaveable { mutableStateOf(emptyList<String>()) }
    val (list, follow) = rememberFollow(items, working?.activity, end.question to end.stopped)
    val scope = rememberCoroutineScope()

    // Each time what was the first item comes near the top, whatever is before it is read.
    val readOlder by rememberUpdatedState(onOlder)
    LaunchedEffect(list, items.firstOrNull()?.id, online) {
        if (!online) return@LaunchedEffect
        snapshotFlow { list.layoutInfo.totalItemsCount > 0 && list.firstVisibleItemIndex <= 2 }.first { it }
        readOlder()
    }

    // What was opened near the bottom comes up from below, and again when its lines have been read.
    var opened by remember { mutableStateOf<String?>(null) }
    val detail = opened?.let { id -> items.filterIsInstance<AgentItem.Step>().find { it.id == id }?.detail }
    LaunchedEffect(opened, detail) { opened?.let { list.reveal(it) } }

    // Whoever says something wants to see it, and what comes of it, wherever they had been reading.
    val said = items.lastOrNull { it is AgentItem.Prompt }?.id
    var seenSaid by remember { mutableStateOf(said) }
    LaunchedEffect(said) {
        if (said != null && seenSaid != null && said != seenSaid) follow.toEnd(list, animated = true)
        seenSaid = said
    }

    fun toggle(id: String) {
        if (id in open) {
            open = open - id
            opened = null
        } else {
            follow.letGo()
            open = open + id
            opened = id
        }
    }

    Box(modifier) {
        LazyColumn(
            Modifier.fillMaxSize(),
            state = list,
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp.coerceAtLeast(bottom)),
        ) {
            itemsIndexed(items, key = { _, item -> item.id }, contentType = { _, item -> item::class }) { index, item ->
                val above = items.getOrNull(index - 1)
                val space = if (above == null) 0.dp else if (closeTogether(above, item)) 6.dp else gap
                Line(space) {
                    when (item) {
                        is AgentItem.Prompt -> Prompt(item.text)
                        is AgentItem.Message -> SelectionContainer {
                            MarkdownText(item.markdown, Modifier.fillMaxWidth())
                        }
                        is AgentItem.Step -> StepCard(
                            step = item,
                            open = item.id in open,
                            online = online,
                            onToggle = { toggle(item.id) },
                            onDetail = { onDetail(item.id) },
                        )
                    }
                }
            }
            val space = if (items.isEmpty()) 0.dp else gap
            working?.activity?.let { activity -> extra("activity", space) { Activity(activity) } }
            end.question?.let { question -> extra("question", space) { QuestionStrip(question, end.onQuestion) } }
            end.stopped?.let { extra("stopped", space) { StoppedCard(agent, it, end.onTerminal, end.onRestart) } }
        }
        AnimatedVisibility(
            visible = !follow.pinned && hasNews(items, follow.lastRead),
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 10.dp),
            enter = fadeIn(),
            exit = fadeOut(),
        ) { NewMessages { scope.launch { follow.toEnd(list, animated = true) } } }
    }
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
private fun Prompt(text: String) = Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
    SelectionContainer {
        Text(
            text,
            Modifier
                .widthIn(max = 332.dp)
                .background(Nyx.colors.sunken, RoundedCornerShape(20.dp, 20.dp, 6.dp, 20.dp))
                .padding(horizontal = 16.dp, vertical = 12.dp),
            style = NyxType.note,
        )
    }
}

@Composable
private fun Activity(text: String) = Row(
    horizontalArrangement = Arrangement.spacedBy(9.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    WorkingDots(20.dp)
    Text(text, style = AgentType.activity, color = Nyx.colors.muted)
}

@Composable
private fun QuestionStrip(question: String, onClick: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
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

/** Something came while the person was reading further up. */
@Composable
private fun NewMessages(onClick: () -> Unit) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(24.dp)
    Row(
        Modifier
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(colors.tint)
            .border(1.dp, colors.line, shape)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(start = 14.dp, end = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.ToBottom, 18.dp, colors.onTint)
        Text(stringResource(R.string.agent_new_messages), style = NyxType.label, color = colors.onTint)
    }
}
