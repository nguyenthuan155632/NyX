package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.Feature
import dev.nyx.android.link.Layout
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Projects
import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The tabs of the Mac behind [link], which is not there either. */
class FakeTabsLink(
    private val scope: CoroutineScope,
    private val link: NyxLink,
    private val agents: FakeAgentLink,
    /** Changes the workspace of the stand-in Mac. */
    private val edit: ((Workspace) -> Workspace) -> Unit,
) : TabsLink {
    private var nextId = 8000L

    /** Why the next thing is not done. */
    var refusal: String? = null

    /** Why what a session can be started with is not read, as long as this is there. */
    var unread: String? = null

    /** Whether it says what it listed. A Mac from before that does not, and closes by force whatever runs. */
    var saysListed = true

    /** What was started, the last one at the end. */
    val started = mutableListOf<TabOrder>()

    private val tabs: List<Tab> get() = link.workspace.value?.windows.orEmpty().flatMap { it.tabs }

    private val kept = FakeProjects()

    /** When a session was begun in a folder from here. */
    private val used = mutableMapOf<String, Long>()

    private val offered: List<SessionFolder> get() {
        val open = tabs.mapNotNull { it.folder }.distinct()
        val more = if (Feature.Workspaces in link.features.value.orEmpty()) kept.folders - open.toSet() else emptyList()
        return (open + more).map { SessionFolder(idOf(it), it, it in open, used[it]) }
    }

    override suspend fun options(): Result<SessionOptions> = answer("read the options") { unread?.let { error(it) } ?: SessionOptions(offered, programs) }

    override suspend fun projects(): Result<Projects> = answer("read the workspaces") { kept.all() }

    override suspend fun addProjects(path: String): Result<Projects> = answer("add the folder") { kept.add(path) }

    override suspend fun removeProjects(id: String): Result<Projects> = answer("take the folder out") { kept.remove(id) }

    /** The tab is there at once, and an agent in it after [FakeAgentLink.START_MS]. */
    override suspend fun start(new: TabOrder): Result<Long> = answer("start a new session") {
        val folder = offered.find { it.id == new.folder }?.label ?: error("this folder is not offered any more: choose another one")
        if (new.prompt.orEmpty().startsWith("!")) error("the agent would run what begins with ! in a shell: say it in words, or type it in the conversation")
        val pane = nextId++
        val tab = Tab(nextId++, new.program, folder, null, Layout.Leaf(pane), listOf(Pane(pane, "shell", Pane.Kind.Shell, Pane.State.Idle)))
        edit { now -> now.copy(windows = now.windows.map { if (it.id == new.window) it.copy(tabs = it.tabs + tab) else it }) }
        started += new
        used[folder] = System.currentTimeMillis() / 1000
        if (!new.isShell) {
            new.prompt?.let { agents.first(pane, it) }
            scope.launch {
                delay(FakeAgentLink.START_MS)
                val model = programs.flatMap { it.models }.find { it.id == new.model }?.name
                edit { now -> now.changePane(pane) { Pane(pane, new.program, Pane.Kind.Agent, Pane.State.Idle, info = model?.let { AgentInfo(it) }) } }
            }
        }
        pane
    }

    override suspend fun rename(tab: Long, name: String): Result<Unit> = answer("rename the tab") {
        find(tab)
        edit { now -> now.changeTab(tab) { it.copy(title = name.trim().ifEmpty { it.folder?.substringAfterLast('/') ?: "shell" }, named = name.isNotBlank()) } }
    }

    override suspend fun close(tab: Long, force: Boolean, listed: String?): Result<TabClosing> = answer("close the tab") {
        val panes = find(tab).panes
        if (tabs.size == 1) error("this is the last tab: closing it would quit NyX on the Mac")
        val busy = panes.filter { it.state == Pane.State.Running || it.state == Pane.State.Working || it.state == Pane.State.Waiting }
        val now = busy.map { it.detail ?: it.name }
        if (now.isNotEmpty() && !allows(force, listed, now)) return@answer TabClosing.Running(now, listed = listedOf(now).takeIf { saysListed })
        edit { now -> now.changeTab(tab) { null } }
        TabClosing.Closed
    }

    private fun find(tab: Long): Tab = tabs.find { it.id == tab } ?: error("this tab is closed")

    private suspend fun <T> answer(what: String, does: () -> T): Result<T> {
        delay(FakeLink.CHANGE_MS)
        val why = refusal ?: "the connection was lost".takeIf { !link.state.value.isUp }
        refusal = null
        return runCatching { if (why != null) error(why) else does() }.recoverCatching { error("Couldn’t $what: ${it.message}.") }
    }

    private fun idOf(folder: String) = "folder ${folder.hashCode()}"

    private companion object {
        fun models(vararg all: Pair<String, String>) = all.map { (id, name) -> SessionModel(id, name) }
        val efforts = listOf("low", "medium", "high", "xhigh", "max")
        val programs = listOf(
            SessionProgram(SessionProgram.SHELL),
            SessionProgram(
                SessionProgram.CLAUDE,
                models(
                    "opus" to "Opus (latest)",
                    "sonnet" to "Sonnet (latest)",
                    "haiku" to "Haiku (latest)",
                    "fable" to "Fable (latest)",
                    "opusplan" to "Opus to plan, Sonnet to work",
                    "claude-sonnet-5-6" to "Sonnet 5.6",
                    "claude-opus-5-6[1m]" to "Opus 5.6 (1M context)",
                    "claude-opus-5-6" to "Opus 5.6",
                    "claude-haiku-5-5" to "Haiku 5.5",
                    "claude-fable-5-2" to "Fable 5.2",
                ),
                efforts,
                listOf("default", "accept edits", "plan", "auto", "don't ask", "bypass permissions"),
            ),
            SessionProgram(SessionProgram.CODEX, models("gpt-6.2-sol" to "GPT-6.2-Sol"), efforts = efforts, modes = listOf("on-request, read-only", "on-request, workspace-write", "never, read-only", "bypass permissions")),
        )
    }
}
