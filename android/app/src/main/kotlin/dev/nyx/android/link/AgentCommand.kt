package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.Serializable

/** Something that can be typed after a "/" to an agent, or a skill of Codex after a "$". */
@Serializable
data class AgentCommand(
    /** With the "/" or the "$". It is what is sent, whole, so it stays as the Mac wrote it. */
    val name: String,
    /** Other names of it, each with that sign. */
    val aliases: List<String> = emptyList(),
    /** What it does, in a line. */
    val about: ShownText? = null,
    /** What can come after it, as "[instructions]". */
    val args: ShownText? = null,
    /** Where it is from: "builtin", "user", "project", "plugin", "skill", or what a later NyX says. */
    val source: String = "",
    private val opens: String? = null,
) {
    /** With nothing after it, it opens something that is answered with keys in the terminal. */
    val opensMenu: Boolean get() = opens == "menu"

    fun isCalled(called: String): Boolean = called == name || called in aliases
}
