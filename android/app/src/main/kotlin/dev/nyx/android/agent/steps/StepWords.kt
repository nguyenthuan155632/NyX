package dev.nyx.android.agent.steps

import dev.nyx.android.R
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Step.Kind
import dev.nyx.android.words.Words

// What the line over folded steps says. Pure functions.

/** "Read 3 files, edited 2, ran 4 commands". A step that is alone speaks for itself. */
fun stepsInWords(steps: List<Step>, words: Words): String {
    steps.singleOrNull()?.let { return it.title }
    val read = filesOf(steps, Kind.Read)
    val edited = filesOf(steps, Kind.Edit)
    fun count(kind: Kind) = steps.count { it.kind == kind }
    val parts = listOf(
        R.plurals.agent_steps_read to read,
        (if (read > 0) R.plurals.agent_steps_edited_too else R.plurals.agent_steps_edited) to edited,
        R.plurals.agent_steps_searched to count(Kind.Search),
        R.plurals.agent_steps_ran to count(Kind.Run),
        R.plurals.agent_steps_other to count(Kind.Other),
    ).filter { it.second > 0 }.map { (text, count) -> words.plural(text, count, count) }
    return parts.reduce { line, part -> words.text(R.string.agent_steps_and, line, part) }.replaceFirstChar { it.uppercase() }
}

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
