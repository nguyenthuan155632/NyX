package dev.nyx.android.agent

import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.pictures.shotsOf
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.PilotPrompt

// What the page makes of the items: messages, and steps folded together. Pure functions.

sealed interface Entry {
    val key: String

    data class Said(val prompt: AgentItem.Prompt) : Entry {
        override val key get() = prompt.id
        val shots: List<Shot> = shotsOf(listOf(prompt))
        private val pilot = PilotPrompt.of(prompt.said)
        val words: String = pilot?.words ?: prompt.said
        val pointed: List<PilotPrompt.Target> = pilot?.targets.orEmpty()
    }

    data class Answer(val message: AgentItem.Message) : Entry {
        override val key get() = message.id
    }

    /** The subagents that were started one after the other, by the steps that did it. */
    data class Agents(override val key: String, val steps: List<Step>) : Entry

    /** Everything the agent did between two messages. */
    data class Steps(override val key: String, val steps: List<Step>) : Entry {
        val shots: List<Shot> = shotsOf(steps)
    }
}

/**
 * Remembers the key of a group of steps by each of its steps. When earlier steps are read, or the first ones go,
 * the group keeps its key, so the list stays where it is and the group stays open.
 */
class StepKeys {
    private val known = mutableMapOf<String, String>()

    /** [taken] are the keys of the groups before it. */
    internal fun of(steps: List<Step>, taken: Set<String>): String {
        val key = steps.firstNotNullOfOrNull { step -> known[step.id]?.takeIf { it !in taken } }
            ?: steps.first { "steps ${it.id}" !in taken }.let { "steps ${it.id}" }
        steps.forEach { known[it.id] = key }
        return key
    }
}

fun entriesOf(items: List<AgentItem>, keys: StepKeys): List<Entry> {
    val entries = mutableListOf<Entry>()
    val steps = mutableListOf<Step>()
    /** Whether [steps] started subagents. The two kinds do not mix. */
    var agents = false
    val taken = mutableSetOf<String>()

    fun endSteps() {
        if (steps.isEmpty()) return
        val key = keys.of(steps, taken)
        taken += key
        entries += if (agents) Entry.Agents(key, steps.toList()) else Entry.Steps(key, steps.toList())
        steps.clear()
    }

    // What the Mac says twice is one all the same: a list takes no two rows of one name.
    for (item in items.distinctBy { it.id }) {
        when (item) {
            is Step -> {
                if (agents != (item.agent != null)) endSteps()
                agents = item.agent != null
                steps += item
            }
            is AgentItem.Prompt -> {
                endSteps()
                entries += Entry.Said(item)
            }
            is AgentItem.Message -> {
                endSteps()
                entries += Entry.Answer(item)
            }
        }
    }
    endSteps()
    return entries
}
