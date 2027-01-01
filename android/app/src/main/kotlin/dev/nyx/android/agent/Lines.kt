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
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * One row of the list. An answer has a row for each of its blocks, so that a long one comes into view piece by piece
 * and not in a single frame. [space] is below it, for the next one: so no row that is there changes when earlier ones are read.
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
        val below = entries.getOrNull(index + 1)?.let { spaceBetween(entry, it) } ?: 0.dp
        if (entry !is Entry.Answer) {
            add(Line(entry.key, Line.Content.Whole(entry), below))
            return@forEachIndexed
        }
        val blocks = Documents.of(entry.message.markdown)
        blocks.forEachIndexed { at, block ->
            // The first keeps the key of the message: whatever comes after it only adds rows.
            val key = if (at == 0) entry.key else "${entry.key} block $at"
            add(Line(key, Line.Content.Part(entry.message.id, block), blocks.getOrNull(at + 1)?.let { spaceBetween(block, it) } ?: below))
        }
    }
}

/** Room around what the person said, less between what the agent did and said. */
private fun spaceBetween(above: Entry, entry: Entry): Dp = when {
    // A quiet line has room of its own around its words: two of them stand close, and so does what is beside one.
    above.isQuiet && entry.isQuiet -> 0.dp
    (above is Entry.Said && entry is Entry.Noted) || (above is Entry.Noted && entry is Entry.Said) -> Space.s12
    above is Entry.Noted || entry is Entry.Noted -> Space.s4
    above is Entry.Said && entry is Entry.Steps -> Space.s4
    above is Entry.Steps && entry is Entry.Said -> Space.s8
    above is Entry.Said || entry is Entry.Said -> Space.s20
    else -> Space.s8
}

/** A line of steps or a notice: small words in a row that is taller than they are. */
private val Entry.isQuiet: Boolean get() = this is Entry.Steps || this is Entry.Noted

/** The [items] that are shown, and their rows. */
class Shown(val items: List<AgentItem>, val lines: List<Line>)

/** From so many characters on, answers are read beside the main thread. What was there before stays that long. */
private const val MUCH = 6_000

@Composable
fun rememberLines(items: List<AgentItem>): Shown {
    val keys = remember { StepKeys() }
    val dark = Nyx.colors.isDark
    var ready by remember { mutableStateOf(emptyList<AgentItem>()) }
    val answers = remember(items) { items.mapNotNull { (it as? AgentItem.Message)?.markdown } }
    val quick = remember(answers) { Documents.unread(answers) < MUCH }
    LaunchedEffect(items, dark) {
        if (!quick) withContext(Dispatchers.Default) { Documents.read(answers, dark) }
        ready = items
    }
    val shown = if (quick) items else ready
    return remember(shown) { Shown(shown, linesOf(entriesOf(shown, keys))) }
}
