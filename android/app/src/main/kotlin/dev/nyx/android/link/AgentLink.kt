package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** The way to the conversations of the agents, beside [NyxLink]. */
interface AgentLink {
    /** Begins to read the conversation of the agent in [pane]. Whoever opens it closes it. */
    fun open(pane: Long): AgentSession
}

/**
 * The conversation of one agent. Every call returns at once; the flows tell what came of it.
 *
 * An answer names the ask it is for. One that arrives after the agent has moved on, or after somebody answered
 * at the Mac, must do nothing: it was given to another question.
 */
interface AgentSession {
    val status: StateFlow<AgentStatus>

    /** Oldest first. An item keeps its id when it changes. */
    val items: StateFlow<List<AgentItem>>

    /** What the agent wants now, if anything. */
    val ask: StateFlow<AgentAsk?>

    /** Free text, sent with Return. */
    fun reply(text: String)

    fun approve(ask: String)

    fun deny(ask: String)

    /** Takes the option at [index], from 0, of a choice. */
    fun choose(ask: String, index: Int)

    /** Asks for the detail of a step. It arrives in [items]. */
    fun detail(id: String)

    /** Starts an agent that has stopped again, in the same pane. */
    fun restart()

    fun close()
}
