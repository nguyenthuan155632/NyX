package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** What a waiting agent asks, in enough detail to answer it from a notification. */
sealed interface Ask {
    val question: String

    /** May the agent do this? */
    data class Permission(
        override val question: String,
        val command: String? = null,
        /** It cannot be undone, so it is never approved with one tap from a notification. */
        val risky: Boolean = false,
        /** What the agent wants, to go after its name: "wants to push". */
        val wish: String? = null,
        /** The lines that say yes and no to this agent. */
        val approve: String = "Yes",
        val deny: String = "No",
    ) : Ask

    data class Choice(override val question: String, val options: List<Option>) : Ask

    /** [short] fits on a button. [answer] is the line that picks this option. */
    data class Option(val label: String, val answer: String, val short: String = label)
}

interface AskSource {
    /** By the id of the pane. A pane that waits without an entry here has only its plain question. */
    val asks: StateFlow<Map<Long, Ask>>
}
