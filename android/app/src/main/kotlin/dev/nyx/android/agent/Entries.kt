package dev.nyx.android.agent

import dev.nyx.android.R
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.pictures.shotsOf
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.words.Words
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

// What the page makes of the items: messages, steps folded together, and days. Pure functions.

sealed interface Entry {
    val key: String

    /** Before the first thing of a day. */
    data class Day(val date: LocalDate) : Entry {
        override val key get() = "day $date"
    }

    data class Said(val prompt: AgentItem.Prompt) : Entry {
        override val key get() = prompt.id
        val shots: List<Shot> get() = shotsOf(listOf(prompt))
    }

    data class Answer(val message: AgentItem.Message) : Entry {
        override val key get() = message.id
    }

    /** Everything the agent did between two messages. */
    data class Steps(override val key: String, val steps: List<Step>) : Entry {
        val shots: List<Shot> get() = shotsOf(steps)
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

fun entriesOf(items: List<AgentItem>, keys: StepKeys, zone: ZoneId): List<Entry> {
    val entries = mutableListOf<Entry>()
    val steps = mutableListOf<Step>()
    val taken = mutableSetOf<String>()
    val days = mutableSetOf<LocalDate>()

    fun endSteps() {
        if (steps.isEmpty()) return
        val key = keys.of(steps, taken)
        taken += key
        entries += Entry.Steps(key, steps.toList())
        steps.clear()
    }

    for (item in items) {
        val date = item.at?.let { Instant.ofEpochSecond(it).atZone(zone).toLocalDate() }
        if (date != null && days.add(date)) {
            endSteps()
            entries += Entry.Day(date)
        }
        when (item) {
            is Step -> steps += item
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

fun dayName(date: LocalDate, today: LocalDate, words: Words): String = when (date) {
    today -> words.text(R.string.agent_today)
    today.minusDays(1) -> words.text(R.string.agent_yesterday)
    else -> DateTimeFormatter.ofPattern(if (date.year == today.year) "EEEE, MMMM d" else "MMMM d, yyyy", Locale.US).format(date)
}
