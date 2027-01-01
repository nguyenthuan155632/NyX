package dev.nyx.android.agent.steps

import dev.nyx.android.R
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Step.Kind
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.words.Words

// What the line over folded steps says. Pure functions.

/**
 * "Thought for 10s, read 3 files, edited 2, ran 4 commands, 1 denied", of the steps and thoughts among [work]. A step that is
 * alone speaks for itself.
 */
fun stepsInWords(work: List<AgentItem>, words: Words): String {
    val steps = work.filterIsInstance<Step>()
    val thoughts = work.filterIsInstance<Thought>()
    if (thoughts.isEmpty()) return doneInWords(steps, words)
    val thought = thoughtInWords(thoughts, words)
    return if (steps.isEmpty()) thought else words.text(R.string.agent_steps_and, thought, doneInWords(steps, words).withinSentence())
}

/** Without the capital it begins with, unless that is a name such as "MCP". */
private fun String.withinSentence() = if (getOrNull(1)?.isLowerCase() == true) replaceFirstChar { it.lowercase() } else this

/** "Thought for 10s", or "Thought" when nobody knows for how long. Several count together. */
fun thoughtInWords(thoughts: List<Thought>, words: Words): String {
    val seconds = thoughts.sumOf { (it.seconds ?: 0).coerceAtLeast(0) }
    return when {
        seconds == 0 -> words.text(R.string.agent_thought)
        seconds < 60 -> words.text(R.string.agent_thought_seconds, seconds)
        else -> words.text(R.string.agent_thought_minutes, seconds / 60, seconds % 60)
    }
}

/** There is something to read in it. */
internal val Thought.hasText: Boolean get() = !text.isNullOrBlank()

private fun doneInWords(steps: List<Step>, words: Words): String {
    steps.singleOrNull()?.let { return it.title }
    val denied = steps.count { it.denied }
    val (waiting, done) = steps.filterNot { it.denied }.partition { it.isUnfinished }
    val read = filesOf(done, Kind.Read)
    val edited = filesOf(done, Kind.Edit)
    fun count(kind: Kind) = done.count { it.kind == kind }
    val parts = listOf(
        R.plurals.agent_steps_read to read,
        (if (read > 0) R.plurals.agent_steps_edited_too else R.plurals.agent_steps_edited) to edited,
        R.plurals.agent_steps_searched to count(Kind.Search),
        R.plurals.agent_steps_ran to count(Kind.Run),
        R.plurals.agent_steps_other to count(Kind.Other),
        R.plurals.agent_steps_denied to denied,
        R.plurals.agent_steps_waiting to waiting.size,
    ).filter { it.second > 0 }.map { (text, count) -> words.plural(text, count, count) }
    return parts.reduce { line, part -> words.text(R.string.agent_steps_and, line, part) }.replaceFirstChar { it.uppercase() }
}

/** It was not let run. The Mac says that in the title alone, and calls it failed as well. */
internal val Step.denied: Boolean get() = failed && title.startsWith("Denied ")

/**
 * It runs, or waits for the person. A Mac that does not say so has it in the title alone, "Run" where it is "Ran" once
 * it is done, and nowhere for a file that is being read: that is called the same before and after.
 */
internal val Step.isUnfinished: Boolean get() = pending || title.substringBefore(' ') in Doing

private val Doing = setOf("Run", "Edit", "Write", "Search", "Ask:", "Use")

/** The same file counts once, and "Read 3 files" as three. */
private fun filesOf(steps: List<Step>, kind: Kind): Int {
    val titles = steps.filter { it.kind == kind }.map { it.title }
    val (many, one) = titles.partition { Several.containsMatchIn(it) }
    return one.toSet().size + many.sumOf { Several.find(it)?.groupValues?.get(1)?.toIntOrNull() ?: 1 }
}

private val Several = Regex("""^\w+ (\d{1,6}) files$""")

/** "Ran pnpm test" as what was done and to what. Null when there is only one word. */
fun targetOf(title: String): Pair<String, String>? {
    val at = title.indexOf(' ')
    return if (at <= 0 || at == title.lastIndex) null else title.substring(0, at) to title.substring(at + 1)
}
