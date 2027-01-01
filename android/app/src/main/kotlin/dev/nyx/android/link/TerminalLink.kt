package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** The way to what is inside the panes. What panes there are comes from [NyxLink.workspace]. */
interface TerminalLink {
    fun open(pane: Long): TerminalSession
}

/**
 * One pane, for as long as it is looked at. The plain calls return at once and their effect shows on the
 * [screen]; the two that suspend wait for an answer of the Mac.
 */
interface TerminalSession {
    val status: StateFlow<TermStatus>

    /** Null until the first screen arrives. */
    val screen: StateFlow<TermScreen?>

    /**
     * Up to [count] lines that end just above line number [before], oldest first. The numbers are those of
     * [TermScreen.top], so an answer stays right when the pane prints meanwhile. Fewer lines, or none, come back
     * where the history ends, and null when the Mac does not answer.
     */
    suspend fun history(before: Long, count: Int): TermHistory?

    /** Reads a picture of the screen or of the history, with at most [maxSide] pixels on its longest side. */
    suspend fun picture(id: String, maxSide: Int): TermShot = TermShot.Failed("")

    /** Text as it was typed. It holds no line break: Return is [TermKey.Enter]. */
    fun type(text: String)

    /** [again] is for a key that is held down and pressed once more by that: such a one may be left out. */
    fun key(
        key: TermKey,
        ctrl: Boolean = false,
        alt: Boolean = false,
        shift: Boolean = false,
        again: Boolean = false,
    )

    /** Text from elsewhere, which the program in the pane may treat as one piece. */
    fun paste(text: String)

    /** Whether [resize] does something. Otherwise the pane keeps the size it has on the Mac. */
    val canResize: Boolean get() = true

    fun resize(cols: Int, rows: Int)

    /** Opens a new pane to the right, or below. */
    fun split(right: Boolean)

    /** Without [force], a pane that is running something stays open and the answer says what it runs. [listed] is as for a tab. */
    suspend fun closePane(force: Boolean, listed: String? = null): CloseAnswer

    /** The screen was left. The pane lives on. */
    fun close()
}
