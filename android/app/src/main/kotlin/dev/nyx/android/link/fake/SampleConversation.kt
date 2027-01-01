package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentAsk.Option
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Notice
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.link.EditLine
import dev.nyx.android.link.EditLine.Kind.Added
import dev.nyx.android.link.EditLine.Kind.Gap
import dev.nyx.android.link.EditLine.Kind.Removed
import dev.nyx.android.link.EditLine.Kind.Same
import dev.nyx.android.link.NoticeKind
import dev.nyx.android.link.StepDetail

/** The conversation of the agent designs. */
object SampleConversation {
    private const val RED = "\u001b[31m"
    private const val GREEN = "\u001b[32m"
    private const val DIM = "\u001b[90m"
    private const val PLAIN = "\u001b[0m"

    const val STOPPED = "Its process ended with code 1. The edits it made are still there."

    /** What it runs with. */
    val info = AgentInfo("Opus 5.6", "high", 14, "$0.32", "plan", "~/code/api-server", "fix/login-timeout")

    val edits: List<AgentItem> = listOf(
        Prompt("p1", "The login keeps timing out before the token refreshes. Find out why and fix it."),
        Message(
            "m1",
            "The refresh timer starts from when the page loads, not from when the token was issued. " +
                "I’ll move it and add a test.",
        ),
        Step("s1", Step.Kind.Read, "Read 3 files", note = "src/auth"),
        Step("s2", Step.Kind.Edit, "Edited timeout.ts", added = 12, removed = 4),
        Step("s3", Step.Kind.Edit, "Edited session.ts", added = 4, removed = 3),
    )

    val working: List<AgentItem> = edits + listOf(
        Step(
            "s4",
            Step.Kind.Run,
            "Ran pnpm test auth",
            result = "1 failed",
            failed = true,
            excerpt = "$RED✗ refreshes before expiry$PLAIN\n" +
                "  expected ${GREEN}200$PLAIN, got ${RED}401$PLAIN",
        ),
        Message("m2", "One test still fails: the clock is mocked after the timer starts. Fixing the order."),
    )

    val tested: List<AgentItem> = edits + Message(
        "m3",
        "All 25 tests pass. The fix needs a new column, so staging has to be migrated before I can check it there.",
    )

    val finished: List<AgentItem> = tested + listOf(
        Thought("t1", "The migration ran, so the whole suite can be tried once more before I say that it holds.", 10),
        Step("s5", Step.Kind.Run, "Ran pnpm test auth", result = "25 passed"),
        Message(
            "m4",
            "The login holds now. What changed:\n\n" +
                "- the timer starts at `issuedAt`, **not** at page load\n" +
                "- `session.ts` asks for a new token *once*, then gives up\n\n" +
                "To try it yourself:\n\n```sh\npnpm test auth --watch\n```",
        ),
        Notice("n1", NoticeKind.Worked, "Worked for 2m 14s"),
        Notice("n2", NoticeKind.Recap, "Recap", "The login no longer times out. **Next**: run the migration in production."),
    )

    /** One of everything that the terminal of an agent says beside the conversation. */
    val noticed: List<AgentItem> = listOf(
        Notice("c1", NoticeKind.Compacted, "Conversation compacted"),
        Notice("c2", NoticeKind.Summary, text = "The login timed out. The refresh timer was moved to `issuedAt`."),
        Notice("c3", NoticeKind.Scheduled, "Scheduled task", "Look at the build again."),
        Prompt("c4", "Is the build green now?"),
        Thought("c5"),
        Step("c6", Step.Kind.Read, "Read build.log"),
        Notice("c7", NoticeKind.Task, "Background command \"pnpm build\" completed (exit code 0)"),
        Notice("c8", NoticeKind.Agent, "reviewer", "I found nothing else in `session.ts`."),
        Notice("c9", NoticeKind.Info, "Goal achieved"),
        Notice("c10", NoticeKind.Error, "API Error: 529 Overloaded"),
        Notice("c11", NoticeKind.Interrupted, "Interrupted by user"),
    )

    fun permission(since: Long) = AgentAsk.Permission(
        id = "a1",
        question = "Run the database migration on staging?",
        tool = "Bash",
        command = "pnpm db:migrate --env staging",
        folder = "~/code/api-server",
        branch = "fix/login-timeout",
        since = since,
    )

    fun risky(since: Long) = AgentAsk.Permission(
        id = "a2",
        question = "Push over the main branch?",
        tool = "Bash",
        command = "git push --force origin main",
        folder = "~/code/web",
        branch = "main",
        risky = true,
        since = since,
    )

    fun choice(since: Long) = AgentAsk.Choice(
        id = "a3",
        question = "How should expired sessions behave?",
        options = listOf(
            Option("Refresh quietly", "The person never notices"),
            Option("Ask them to sign in", "Safer, but interrupts"),
            Option("Refresh once, then ask", "What the web app does today"),
        ),
        since = since,
    )

    /** What the Mac would send for a step that is opened. */
    fun detail(step: Step): StepDetail = if (step.agent != null) SampleSubAgents.report else when (step.kind) {
        Step.Kind.Edit -> StepDetail.Diff(edit)
        Step.Kind.Run -> StepDetail.Output(if (step.failed) failedRun else passedRun)
        else -> StepDetail.Output("src/auth/timeout.ts\nsrc/auth/session.ts\nsrc/auth/token.ts")
    }

    private val edit = listOf(
        EditLine(Same, "export function startRefresh(token) {", 28),
        EditLine(Removed, "  const ttl = 15 * 60_000", 29),
        EditLine(Removed, "  setTimeout(refresh, ttl - EARLY)", 30),
        EditLine(Added, "  const age = Date.now() - token.issuedAt", 29),
        EditLine(Added, "  const left = token.ttl - age - EARLY", 30),
        EditLine(Added, "  setTimeout(refresh, Math.max(0, left))", 31),
        EditLine(Same, "}", 32),
        EditLine(Gap, ""),
        EditLine(Same, "export function stopRefresh() {", 41),
        EditLine(Added, "  clearTimeout(timer)", 42),
    )

    private const val failedRun = "$DIM> vitest run auth$PLAIN\n\n" +
        "$GREEN✓$PLAIN session.test.ts $DIM(18)$PLAIN\n" +
        "$RED✗ timeout.test.ts$PLAIN $DIM(7)$PLAIN\n" +
        "  $RED✗ refreshes before expiry$PLAIN\n" +
        "    expected ${GREEN}200$PLAIN, got ${RED}401$PLAIN\n\n" +
        "Tests  ${RED}1 failed$PLAIN | ${GREEN}24 passed$PLAIN"

    private const val passedRun = "$DIM> vitest run auth$PLAIN\n\n" +
        "$GREEN✓$PLAIN session.test.ts $DIM(18)$PLAIN\n" +
        "$GREEN✓$PLAIN timeout.test.ts $DIM(7)$PLAIN\n\n" +
        "Tests  ${GREEN}25 passed$PLAIN $DIM in 1.7s$PLAIN"
}
