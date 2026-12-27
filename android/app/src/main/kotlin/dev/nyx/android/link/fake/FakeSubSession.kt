package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Unsent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

/** The conversation of a subagent of the sample, which stands still. */
internal class FakeSubSession(item: String, now: Long) : AgentSession {
    private val sample = SampleSubAgents.of(item, now)
    private val _items = MutableStateFlow(sample?.items.orEmpty())

    override val status: StateFlow<AgentStatus> = MutableStateFlow(sample?.status ?: AgentStatus.Unavailable)
    override val items: StateFlow<List<AgentItem>> = _items
    override val ask: StateFlow<AgentAsk?> = MutableStateFlow(null)
    override val info: StateFlow<AgentInfo?> = MutableStateFlow(SampleSubAgents.info.takeIf { sample != null })
    override val refusal: StateFlow<String?> = MutableStateFlow(SampleSubAgents.REFUSAL.takeIf { sample == null })

    override fun detail(id: String) = _items.update { all ->
        all.map { if (it is AgentItem.Step && it.id == id) it.copy(detail = SampleConversation.detail(it)) else it }
    }

    override fun reply(text: String, failed: ((Unsent) -> Unit)?, done: () -> Unit) = Unit
    override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
    override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
    override fun restart() = Unit
    override fun close() = Unit
}
