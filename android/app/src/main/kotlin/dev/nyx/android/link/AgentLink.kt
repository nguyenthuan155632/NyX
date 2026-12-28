package dev.nyx.android.link

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** The way to the conversations of the agents, beside [NyxLink]. */
interface AgentLink {
    /** Begins to read the conversation of the agent in [pane]. Whoever opens it closes it. */
    fun open(pane: Long): AgentSession

    /**
     * Begins to read the conversation of the subagent that the step [item] of the agent in [pane] started, or a
     * subagent of it. Nothing can be said to it.
     */
    fun openSub(pane: Long, item: String): AgentSession

    /** To answer the agent in [pane] without reading its conversation. */
    fun answers(pane: Long): AskAnswers

    /**
     * Reads one of the pictures of [item], with at most [maxSide] pixels on its longest side. [sub] is the step that
     * started the subagent whose picture it is.
     */
    suspend fun picture(pane: Long, item: String, picture: String, maxSide: Int, sub: String? = null): Loaded<PictureData>

    /**
     * Opens a tab with a new agent like the one in [pane]: the same program, model, effort, mode and folder. Gives the pane
     * where it starts, or null when that did not work, which the user was told by then. Whoever asks may stop waiting: it is
     * done and told all the same.
     */
    suspend fun startLike(pane: Long): Long?
}

/**
 * The ways to answer what an agent asks. An answer names the ask it is for. One that arrives after the agent has
 * moved on, or after somebody answered at the Mac, must do nothing: it was given to another question.
 */
interface AskAnswers {
    /**
     * [refused] gets the reason, as a sentence for the user, when the Mac does not take the answer. It is unsure when no word
     * came back: the answer may have arrived all the same.
     */
    fun approve(ask: String, refused: (why: String, unsure: Boolean) -> Unit = { _, _ -> })

    fun deny(ask: String, refused: (why: String, unsure: Boolean) -> Unit = { _, _ -> })

    /** Takes the option at [index], from 0, of a choice. */
    fun choose(ask: String, index: Int, refused: (why: String, unsure: Boolean) -> Unit = { _, _ -> })
}

/**
 * The [text] of a reply that got no "done" from the Mac. With [unsure], a sentence for the user, it may have arrived.
 * [run] is what the Mac called its run then: after another one somebody else may be in the pane.
 */
data class Unsent(val text: String, val unsure: String? = null, val run: String? = null)

/** The conversation of one agent. Every call returns at once; the flows tell what came of it. */
interface AgentSession : AskAnswers {
    val status: StateFlow<AgentStatus>

    /** Oldest first. An item keeps its id when it changes. */
    val items: StateFlow<List<AgentItem>>

    /** What the agent wants now, if anything. */
    val ask: StateFlow<AgentAsk?>

    /** What it runs with, as far as that is known. */
    val info: StateFlow<AgentInfo?> get() = NoInfo

    /** How many subagents of it work now. */
    val agentsRunning: StateFlow<Int> get() = NoneRunning

    /** Why there is nothing to read, in the words of the Mac. */
    val refusal: StateFlow<String?> get() = NoRefusal

    /**
     * Free text, sent with Return. [done] is called when the agent has it, on the thread of the link. When it does not get
     * there [failed] has it, or [unsent] without one.
     */
    fun reply(text: String, failed: ((Unsent) -> Unit)? = null, done: () -> Unit = {})

    /** What can be typed after a "/", none when the Mac does not say, and null when it cannot be asked. */
    suspend fun commands(): List<AgentCommand>? = emptyList()

    /** A reply that did not reach the agent, for the user to have back. */
    val unsent: StateFlow<Unsent?> get() = NothingUnsent

    fun takeUnsent() = Unit

    /** Asks for the detail of a step. It arrives in [items]. */
    fun detail(id: String)

    /** Reads on before the first of [items], if there is more. */
    fun older() = Unit

    /** Whether that is going on. */
    val readingOlder: StateFlow<Boolean> get() = NotReading

    /** Starts an agent that has stopped again, in the same pane. */
    fun restart()

    fun close()
}

private val NotReading: StateFlow<Boolean> = MutableStateFlow(false)
private val NoInfo: StateFlow<AgentInfo?> = MutableStateFlow(null)
private val NoneRunning: StateFlow<Int> = MutableStateFlow(0)
private val NoRefusal: StateFlow<String?> = MutableStateFlow(null)
private val NothingUnsent: StateFlow<Unsent?> = MutableStateFlow(null)
