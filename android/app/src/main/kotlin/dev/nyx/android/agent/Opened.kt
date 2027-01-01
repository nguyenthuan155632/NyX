package dev.nyx.android.agent

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import dev.nyx.android.agent.pictures.PictureViewer
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.shotsOf
import dev.nyx.android.agent.steps.StepSheet
import dev.nyx.android.agent.steps.thoughtInWords
import dev.nyx.android.link.AgentItem
import dev.nyx.android.words.rememberWords

/** What was opened over the conversation: at most one of a step, a message, a note and a picture, by its id or key. */
internal class Opened(private val get: () -> String?, private val set: (String?) -> Unit, onAgent: (AgentItem.Step) -> Unit) {
    fun close() = set(null)

    fun of(kind: String): String? = get()?.takeIf { it.startsWith(kind) }?.removePrefix(kind)

    val taps = ConversationTaps(
        step = { set(STEP + it.id) },
        picture = { set(PICTURE + it.key) },
        message = { set(MESSAGE + it) },
        note = { set(MESSAGE + it) },
        pointed = { id, at -> set("$POINTED$at $id") },
        agent = onAgent,
    )

    companion object {
        const val STEP = "step "
        const val PICTURE = "picture "
        const val MESSAGE = "message "
        const val POINTED = "pointed "
    }
}

@Composable
internal fun rememberOpened(onAgent: (AgentItem.Step) -> Unit): Opened {
    val agent by rememberUpdatedState(onAgent)
    var what by rememberSaveable { mutableStateOf<String?>(null) }
    return remember { Opened({ what }, { what = it }, { agent(it) }) }
}

/** The sheet of a step or a message, or the pictures. What is no longer in the conversation closes by itself. */
@Composable
internal fun OpenedOverPage(opened: Opened, items: List<AgentItem>, pictures: Pictures, online: Boolean, onDetail: (String) -> Unit) {
    opened.of(Opened.STEP)?.let { id ->
        val step = items.find { it.id == id } as? AgentItem.Step ?: return@let
        StepSheet(step, online, { onDetail(id) }, opened::close)
    }
    opened.of(Opened.MESSAGE)?.let { id ->
        when (val item = items.find { it.id == id }) {
            is AgentItem.Prompt -> MessageSheet(Entry.Said(item).words, isMarkdown = false, opened::close)
            is AgentItem.Message -> MessageSheet(item.markdown, isMarkdown = true, opened::close)
            is AgentItem.Thought -> MessageSheet(item.text.orEmpty(), isMarkdown = true, opened::close, thoughtInWords(listOf(item), rememberWords()))
            is AgentItem.Notice -> MessageSheet(item.text.orEmpty(), isMarkdown = true, opened::close, noticeInWords(item, rememberWords()))
            else -> Unit
        }
    }
    opened.of(Opened.POINTED)?.let { what ->
        val prompt = items.find { it.id == what.substringAfter(' ') } as? AgentItem.Prompt ?: return@let
        Entry.Said(prompt).pointed.getOrNull(what.substringBefore(' ').toInt())?.let { PointedSheet(it, opened::close) }
    }
    opened.of(Opened.PICTURE)?.let { key ->
        val shots = shotsOf(items)
        val first = shots.find { it.key == key } ?: return@let
        PictureViewer(shots, first, pictures, online, opened::close)
    }
}
