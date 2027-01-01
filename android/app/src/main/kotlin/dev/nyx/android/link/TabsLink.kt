package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** What can be done with the tabs of the Mac, beside [NyxLink]. What fails has the reason, as a sentence for the user. */
interface TabsLink {
    /** Reads what a new session can be made of, with [Feature.NewTabs]. */
    suspend fun options(): Result<SessionOptions>

    /** Opens a tab with it. Gives the pane, which is a shell until an agent has started there. */
    suspend fun start(new: TabOrder): Result<Long>

    /** With [Feature.TabMenu], as is [close]. Without a [name] the tab makes its own again. */
    suspend fun rename(tab: Long, name: String): Result<Unit>

    /** Without [force], not when something runs in it. With [listed], only as long as that is what the person was told of. */
    suspend fun close(tab: Long, force: Boolean, listed: String? = null): Result<TabClosing>

    /** The folders whose projects are among the [options], with [Feature.Workspaces], as are the next two. Each gives all there are then. */
    suspend fun projects(): Result<Projects>

    /** Adds the one at this [path], as the person typed it. */
    suspend fun addProjects(path: String): Result<Projects>

    /** Takes one out that a phone added. */
    suspend fun removeProjects(id: String): Result<Projects>
}

/** Everything that a new session can be asked for. */
@Serializable
data class SessionOptions(val folders: List<SessionFolder> = emptyList(), val programs: List<SessionProgram> = emptyList())

/** A folder that a session can begin in. The [id] is no path, and [label] is only to be shown. */
@Serializable
data class SessionFolder(
    val id: String,
    val label: ShownText,
    /** A pane is open there. A Mac from before there were [Projects] does not say it: there all of them are. */
    val open: Boolean = false,
    /** Unix seconds when a phone began a session there last. */
    val used: Long? = null,
)

/** A program and what it can be started with. Where a list is empty the Mac offers nothing. */
@Serializable
data class SessionProgram(
    val program: String,
    val models: List<SessionModel> = emptyList(),
    val efforts: List<String> = emptyList(),
    val modes: List<String> = emptyList(),
) {
    /** It takes no options, and no prompt: it would run it. */
    val isShell: Boolean get() = program == SHELL

    companion object {
        const val SHELL = "shell"
        const val CLAUDE = "claude"
        const val CODEX = "codex"
    }
}

/** [id] is what is sent, [name] what is shown. */
@Serializable
data class SessionModel(val id: String, val name: ShownText)

/** What is wanted in a new tab. What is null is as the program has it by itself. */
data class TabOrder(
    val window: Long,
    val folder: String,
    val program: String,
    val model: String? = null,
    val effort: String? = null,
    val mode: String? = null,
    /** What the agent is told first. */
    val prompt: String? = null,
) {
    val isShell: Boolean get() = program == SessionProgram.SHELL
}

/** What came of closing a tab. */
@Serializable
sealed interface TabClosing {
    @Serializable
    @SerialName("closed")
    data object Closed : TabClosing

    /**
     * It is still there. [commands] run in it, and [others] whose names the Mac does not tell. [listed] stands for all of them, and
     * goes back with the yes of the person. A Mac from before there was one leaves it out.
     */
    @Serializable
    @SerialName("running")
    data class Running(val commands: List<ShownText> = emptyList(), val others: Int = 0, val listed: String? = null) : TabClosing
}
