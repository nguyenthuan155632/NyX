package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.withDialogs

/** The content of the two home designs. [now] is in Unix seconds. */
object SampleWorkspace {
    const val MAC_NAME = "MacBook Pro"

    private const val MINUTE = 60L
    private const val CLAUDE = 11L

    /** The pane with a web page, which can be looked at. */
    const val WEB_PAGE = 23L

    fun waiting(now: Long): Workspace = workspace(
        now,
        Pane(
            id = CLAUDE,
            name = "claude",
            kind = Kind.Agent,
            state = State.Waiting,
            since = now - 2 * MINUTE,
            question = "Run the database migration on staging?",
            info = AgentInfo("Opus 5.6", contextPct = 14),
        ),
    )

    /** The agent waits, and is not for the phone. */
    fun kept(now: Long): Workspace = workspace(
        now,
        Pane(CLAUDE, "claude", Kind.Agent, State.Waiting, Pane.KEPT, now - 2 * MINUTE),
    )

    /** The agent waits in its terminal, and nothing of that can be answered from the phone. */
    fun dialog(now: Long): Workspace = workspace(
        now,
        Pane(CLAUDE, "claude", Kind.Agent, State.Waiting, since = now - 2 * MINUTE, question = "dialog open", info = AgentInfo("Opus 5.6", contextPct = 14)),
    ).withDialogs()

    fun quiet(now: Long): Workspace = workspace(
        now,
        Pane(CLAUDE, "claude", Kind.Agent, State.Working, since = now - 6 * MINUTE, info = AgentInfo("Opus 5.6", contextPct = 14)),
    )

    private fun workspace(now: Long, claude: Pane) = Workspace(
        listOf(
            Window(id = 1, number = 1, tabs = listOf(apiServer(now, claude), web(now))),
            Window(id = 2, number = 2, tabs = listOf(infra())),
        ),
    )

    private fun apiServer(now: Long, claude: Pane) = Tab(
        id = 1,
        title = "api-server",
        folder = "~/code/api-server",
        branch = "fix/login-timeout",
        layout = Layout.Split(
            vertical = true,
            ratio = 0.5f,
            first = Layout.Leaf(claude.id),
            second = Layout.Split(false, 0.5f, Layout.Leaf(12), Layout.Leaf(13)),
        ),
        panes = listOf(
            claude,
            Pane(12, "dev server", Kind.Command, State.Running, "pnpm dev", now - 42 * MINUTE),
            Pane(13, "shell", Kind.Shell, State.Idle),
        ),
    )

    private fun web(now: Long) = Tab(
        id = 2,
        title = "web",
        folder = "~/code/web",
        branch = "feat/new-checkout",
        layout = Layout.Split(true, 0.5f, Layout.Leaf(21), Layout.Split(false, 0.5f, Layout.Leaf(22), Layout.Leaf(WEB_PAGE))),
        panes = listOf(
            Pane(21, "codex", Kind.Agent, State.Working, since = now - 3 * MINUTE, info = AgentInfo("GPT 5.5", contextPct = 41)),
            Pane(22, "tests", Kind.Command, State.Finished, "all passed", now - 5 * MINUTE),
            Pane(WEB_PAGE, "Checkout", Kind.Web, State.Idle, "localhost:3000/checkout"),
        ),
    )

    private fun infra() = Tab(
        id = 3,
        title = "infra",
        folder = "~/code/infra",
        branch = "main",
        layout = Layout.Leaf(31),
        panes = listOf(Pane(31, "shell", Kind.Shell, State.Idle)),
    )
}
