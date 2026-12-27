package dev.nyx.android.agent.sub

import dev.nyx.android.R
import dev.nyx.android.agent.joined
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.SubAgent.State
import dev.nyx.android.words.Words

// The subagents of a conversation taken together. Pure functions.

/** A subagent, by the [step] that started it. */
data class Member(val step: Step, val agent: SubAgent, val asks: Boolean = false)

/**
 * The subagents that are to be seen in [items]: first the one that asks, whose step is [asking], then those that work, as
 * they were started, then the others, the last to end before the rest.
 */
fun teamOf(items: List<AgentItem>, asking: String?): List<Member> =
    items.mapNotNull { item -> (item as? Step)?.agent?.let { Member(item, it, asks = item.id == asking) } }
        .withIndex()
        .sortedWith(
            compareBy<IndexedValue<Member>> { (_, it) -> if (it.asks) 0 else if (it.agent.state == State.Running) 1 else 2 }
                .thenByDescending { (_, it) -> if (it.agent.state == State.Running) 0 else it.agent.ended ?: 0 }
                .thenBy { (at, it) -> if (it.agent.state == State.Running) at else -at },
        )
        .map { it.value }
        // What the Mac says twice is one all the same: a list takes no two rows of one name.
        .distinctBy { it.step.id }

/** How many work, are done and have failed. [closed] is over: nothing works there. */
data class TeamCount(val working: Int, val done: Int, val failed: Int) {
    val all: Int get() = working + done + failed

    companion object {
        fun of(agents: List<SubAgent>): TeamCount =
            TeamCount(agents.count { it.state == State.Running }, agents.count { it.state == State.Done }, agents.count { it.state == State.Failed })

        /** The Mac counts as [running] also those whose step is not among what was read, and those of other subagents. */
        fun of(agents: List<SubAgent>, running: Int, closed: Boolean): TeamCount =
            of(agents).let { it.copy(working = if (closed) 0 else maxOf(it.working, running)) }
    }
}

/** What the way to all of them says, in the bar at the top. Null when there are none. */
fun TeamCount.label(words: Words, live: Boolean = true): String? = when {
    working > 0 && !live -> words.plural(R.plurals.agent_subs, all, all)
    working > 0 -> words.plural(R.plurals.agent_subs_at_work, working, working)
    all == 0 -> null
    failed > 0 -> joined(listOf(words.plural(R.plurals.agent_subs, all, all), words.text(R.string.agent_subs_failed, failed)), words)
    else -> words.plural(R.plurals.agent_subs_done, all, all)
}

/** "3 agents · 2 working · 1 done", or "3 agents done". */
fun TeamCount.inWords(words: Words): String = if (done == all) words.plural(R.plurals.agent_subs_done, all, all) else joined(
    listOf(
        words.plural(R.plurals.agent_subs, all, all),
        working.takeIf { it > 0 }?.let { words.text(R.string.agent_subs_working, it) },
        done.takeIf { it > 0 }?.let { words.text(R.string.agent_subs_done, it) },
        failed.takeIf { it > 0 }?.let { words.text(R.string.agent_subs_failed, it) },
    ),
    words,
).orEmpty()
