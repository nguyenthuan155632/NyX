package dev.nyx.android.agent

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.markdown.Block
import dev.nyx.android.agent.markdown.Documents
import dev.nyx.android.agent.markdown.spaceBetween
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.Space
import dev.nyx.android.link.AgentItem
import java.time.ZoneId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * One row of the list. An answer has a row for each of its blocks, so that a long one comes into view piece by piece
 * and not in a single frame. [space] is above it.
 */
data class Line(val key: String, val content: Content, val space: Dp) {
    /** Rows of the same kind take over from each other what they are made of. */
    val kind: Any get() = if (content is Content.Part) content.block::class else (content as Content.Whole).entry::class

    sealed interface Content {
        data class Whole(val entry: Entry) : Content

        /** A block of the answer with the id [message]. */
        data class Part(val message: String, val block: Block) : Content
    }
}

fun linesOf(entries: List<Entry>): List<Line> = buildList {
    entries.forEachIndexed { index, entry ->
        val space = spaceAbove(entries.getOrNull(index - 1), entry)
        if (entry !is Entry.Answer) {
            add(Line(entry.key, Line.Content.Whole(entry), space))
            return@forEachIndexed
        }
        val blocks = Documents.of(entry.message.markdown)
        blocks.forEachIndexed { at, block ->
            // The first keeps the key of the message: whatever comes after it only adds rows.
            val key = if (at == 0) entry.key else "${entry.key} block $at"
            add(Line(key, Line.Content.Part(entry.message.id, block), if (at == 0) space else spaceBetween(blocks[at - 1], block)))
        }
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

/** The [items] that are shown, and their rows. */
class Shown(val items: List<AgentItem>, val lines: List<Line>)

/** From so many characters on, answers are read beside the main thread. What was there before stays that long. */
private const val MUCH = 6_000

@Composable
fun rememberLines(items: List<AgentItem>): Shown {
    val keys = remember { StepKeys() }
    val zone = remember { ZoneId.systemDefault() }
    val dark = Nyx.colors.isDark
    var ready by remember { mutableStateOf(emptyList<AgentItem>()) }
    val answers = remember(items) { items.mapNotNull { (it as? AgentItem.Message)?.markdown } }
    val quick = remember(answers) { Documents.unread(answers) < MUCH }
    LaunchedEffect(items, dark) {
        if (!quick) withContext(Dispatchers.Default) { Documents.read(answers, dark) }
        ready = items
    }
    val shown = if (quick) items else ready
    return remember(shown) { Shown(shown, linesOf(entriesOf(shown, keys, zone))) }
}
