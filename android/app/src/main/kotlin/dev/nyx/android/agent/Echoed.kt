package dev.nyx.android.agent

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.attach.Echo
import dev.nyx.android.attach.Outgoing
import dev.nyx.android.attach.placesOf
import dev.nyx.android.attach.strangers
import dev.nyx.android.attach.withEchoes
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Loaded
import kotlinx.coroutines.delay

/** The conversation with what was said here and is not told by the Mac yet. */
class Echoed(val items: List<AgentItem>, val states: Map<String, Echo.State>, val pictures: Pictures)

/**
 * Puts what was sent at the end of what the Mac tells. A prompt of the Mac takes the place of its echo in the same frame, under
 * the same name: there is never one too many, and the row stays where it is.
 */
@Composable
internal fun rememberEchoed(outgoing: Outgoing?, view: AgentView, pictures: Pictures): Echoed {
    val echoes = outgoing?.echoes ?: return remember(view.items, pictures) { Echoed(view.items, emptyMap(), pictures) }
    val all = echoes.all
    val before = echoes.places
    val places = remember(view.items, all, before) { placesOf(view.items, all, before) }
    SideEffect { outgoing.told(echoes.tell(view.items, places)) }

    val strangers = remember(view.items, all, places) { strangers(view.items, all, places) }
    val idle = view.status == AgentStatus.Finished || view.status == AgentStatus.Ready
    val sent = all.filter { it.state == Echo.State.Sent }.map { it.id }
    val items by rememberUpdatedState(view.items)
    LaunchedEffect(sent, strangers, idle) {
        if (sent.isEmpty()) return@LaunchedEffect
        delay(SETTLES_MS)
        outgoing.settle(items, idle)
        if (!idle) return@LaunchedEffect
        delay(LONG_MS)
        outgoing.settle(items, idle = true, long = true)
    }

    val shown = remember(outgoing, pictures) { EchoPictures(outgoing, pictures) }
    return remember(view.items, view.isRead, all, places, shown) {
        // Alone they would stand where the whole conversation is about to be.
        if (view.items.isEmpty() && !view.isRead && all.none { it.state == Echo.State.First }) return@remember Echoed(view.items, emptyMap(), shown)
        shown.names = places.entries.associate { (prompt, echo) -> echo to prompt }
        shown.order = if (places.isEmpty()) emptyMap() else view.items.filterIsInstance<AgentItem.Prompt>().filter { it.id in places }.associate { places.getValue(it.id) to it.pictures.map { of -> of.id } }
        Echoed(withEchoes(view.items, all, places, echoes.told), all.associate { it.id to it.state }, shown)
    }
}

/** Whether the Mac has told what is in it, which can be nothing. */
private val AgentView.isRead: Boolean
    get() = (if (status is AgentStatus.ReadOnly) status.last else status) !in listOf(null, AgentStatus.Loading)

/** The pictures on this phone, until those of the Mac are read. */
private class EchoPictures(private val outgoing: Outgoing, private val mac: Pictures) : Pictures {
    private fun real(shot: Shot): Shot = names[shot.item]?.let { shot.copy(item = it) } ?: shot

    private fun here(shot: Shot): ImageBitmap? = if (shot.ref.id.startsWith(Echo.LOCAL)) local(shot.item).find { "${Echo.LOCAL}${it.id}" == shot.ref.id }?.thumb else null

    private fun local(item: String) = outgoing.echoes.pictures(item)

    /** The Mac tells them in the order in which they were sent. */
    private fun stead(shot: Shot): ImageBitmap? = order[shot.item]?.indexOf(shot.ref.id)?.let { local(shot.item).getOrNull(it) }?.thumb

    /** What the Mac calls the prompts that took a place. */
    var names = emptyMap<String, String>()

    /** The pictures of the prompts that took a place, by the name of that. */
    var order = emptyMap<String, List<String>>()

    override fun kept(shot: Shot): ImageBitmap? = here(shot) ?: mac.kept(real(shot)) ?: stead(shot)

    override suspend fun load(shot: Shot, side: Int): Loaded<ImageBitmap> =
        if (shot.ref.id.startsWith(Echo.LOCAL)) here(shot)?.let { Loaded.Ready(it) } ?: Loaded.Loading else mac.load(real(shot), side)
}

/** So long the Mac has to tell what it took. */
internal const val SETTLES_MS = 4_000L

/** An agent that has done nothing for so long after a text was sent did not get it. */
private const val LONG_MS = 30_000L
