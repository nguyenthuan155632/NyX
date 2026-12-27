package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.AskedBy
import dev.nyx.android.link.StepDetail
import dev.nyx.android.link.SubAgent

/** An agent with three subagents: one that works, one that is done and one that failed. */
object SampleSubAgents {
    const val RUNNING = "sub1"
    const val DONE = "sub2"
    const val FAILED = "sub3"
    const val NESTED = "sub4"
    const val REFUSAL = "nothing is known of what this subagent does"

    const val REPORT = "The session is compared in **two units**:\n\n- `isExpired` takes seconds\n" +
        "- `Session.expires` has milliseconds\n\nNo other place does that."

    fun items(now: Long): List<AgentItem> = listOf(
        Prompt("sp1", "Sessions end at the wrong time. Look at the table, the cart and the tests at once."),
        Message("sm1", "I’ll have three agents look at it, one for each."),
        Step("ss1", Step.Kind.Read, "Read 2 files", "src/auth"),
        step(DONE, SubAgent("a2", "Check the sessions table", "Explore", "Haiku 5.5", SubAgent.State.Done, 12, now - 200, now - 75, report = true)),
        step(RUNNING, SubAgent("a1", "Read the cart", "Explore", "Haiku 5.5", SubAgent.State.Running, 3, now - 45)),
        step(FAILED, SubAgent("a3", "Run the slow tests", "general-purpose", "Opus 5.6", SubAgent.State.Failed, 1, now - 190, now - 182)),
    )

    /** What the subagent of [item] has said and done, or null when nobody knows. */
    fun of(item: String, now: Long): Conversation? = when (item) {
        RUNNING -> Conversation(
            AgentStatus.Working("Reading cart.ts"),
            listOf(
                Prompt("c1", "Find out how the cart uses the session, and whether it compares its end with the time."),
                Step("c2", Step.Kind.Search, "Searched for expires", result = "14 matches"),
                Step("c3", Step.Kind.Read, "Read 6 files", "src/cart"),
                Message("c4", "The cart asks `isExpired` and has no comparison of its own. One more file."),
                step(NESTED, SubAgent("a4", "Look for copies of the cart", "Explore", "Haiku 5.5", SubAgent.State.Running, 1, now - 8)),
            ),
        )
        DONE -> Conversation(
            AgentStatus.Finished,
            listOf(
                Prompt("d1", "Find every place where the end of a session is compared with the time, and say in which unit."),
                Step("d2", Step.Kind.Search, "Searched for expires", result = "14 matches"),
                Step("d3", Step.Kind.Read, "Read 6 files", "src/auth"),
                Step("d4", Step.Kind.Run, "Ran pnpm test --list auth", result = "25 tests"),
                Message("d5", REPORT),
            ),
        )
        NESTED -> Conversation(AgentStatus.Working("Searching"), listOf(Prompt("n1", "Is there a second cart anywhere?")))
        else -> null
    }

    val info = AgentInfo("Haiku 5.5", "low", 6)
    val report = StepDetail.Output(REPORT)

    fun ask(since: Long) = AgentAsk.Permission(
        id = "a7",
        question = "Read the cart of a customer?",
        tool = "Bash",
        command = "pnpm db:show carts --limit 1",
        folder = "~/code/api-server",
        branch = "fix/login-timeout",
        since = since,
        agent = AskedBy("Read the cart", "Explore", RUNNING),
    )

    class Conversation(val status: AgentStatus, val items: List<AgentItem>)

    private fun step(id: String, agent: SubAgent) =
        Step(id, Step.Kind.Other, "Agent: ${agent.name}", failed = agent.state == SubAgent.State.Failed, agent = agent)
}
