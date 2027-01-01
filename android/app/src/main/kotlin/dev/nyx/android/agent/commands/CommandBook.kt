package dev.nyx.android.agent.commands

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.link.AgentCommand

/** The commands of one agent. They are asked for when a "/" or a "$" is typed, and kept for a short while. */
@Stable
class CommandBook(
    private val now: () -> Long = { System.nanoTime() / 1_000_000 },
    /** Null when nobody knows, as without the connection. */
    private val read: suspend () -> List<AgentCommand>?,
) {
    var all by mutableStateOf<List<AgentCommand>>(emptyList())
        private set

    /** The Mac was asked, and has none to offer. */
    var isEmpty by mutableStateOf(false)
        private set
    private var readAt: Long? = null

    suspend fun look() {
        val before = readAt
        if (before != null && now() - before < KEPT_MS) return
        val new = read() ?: return
        readAt = now()
        all = new
        isEmpty = new.isEmpty()
    }

    internal companion object {
        const val KEPT_MS = 60_000L
    }
}
