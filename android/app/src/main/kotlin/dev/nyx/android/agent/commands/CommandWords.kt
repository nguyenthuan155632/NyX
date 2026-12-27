package dev.nyx.android.agent.commands

import dev.nyx.android.link.AgentCommand
import java.text.Normalizer

/** What may be the beginning of a command: a "/", first of all, and nothing after its name. */
internal fun nameTyped(text: String): String? = text.takeIf { it.startsWith('/') && it.none(Char::isWhitespace) }

/**
 * Those that [typed] may become, in the order of the Mac within each kind: a name that begins with it, then another name
 * or a word of the name that does, then what has it somewhere.
 */
internal fun List<AgentCommand>.like(typed: String): List<AgentCommand> {
    val letters = typed.drop(1).unmarked()
    if (letters.isEmpty()) return this
    fun rank(command: AgentCommand): Int? {
        val name = command.name.drop(1).unmarked()
        val others = command.aliases.map { it.drop(1).unmarked() }
        return when {
            name.startsWith(letters, ignoreCase = true) -> 0
            others.any { it.startsWith(letters, ignoreCase = true) } || (listOf(name) + others).any { it.mayBecome(letters) } -> 1
            (listOf(name) + others).any { it.contains(letters, ignoreCase = true) } -> 2
            else -> null
        }
    }
    return mapNotNull { command -> rank(command)?.let { it to command } }.sortedBy { it.first }.map { it.second }
}

/**
 * The command that the agent would take [text] for, although it has only a part of its name: with Return it runs what its
 * menu has lit. The Mac refuses such a text by the same rule. Null when the name is whole, or like none.
 */
internal fun List<AgentCommand>.meantBy(text: String): AgentCommand? {
    val name = nameTyped(text.trim().takeWhile { !it.isWhitespace() })?.drop(1)?.takeIf { it.isNotEmpty() } ?: return null
    val names = flatMap { command -> (listOf(command.name) + command.aliases).map { it.drop(1) } }
    // Who types what comes after the ":" means that one.
    if (names.any { it == name || (':' in it && it.substringAfterLast(':') == name) }) return null
    return like("/$name").firstOrNull { command -> (listOf(command.name) + command.aliases).any { it.drop(1).mayBecome(name) } }
}

/** [text] with the whole name of [command], ready for what can come after it. */
internal fun completed(command: AgentCommand, text: String): String {
    val rest = text.trim().dropWhile { !it.isWhitespace() }.trim()
    return if (rest.isEmpty() && command.args == null) command.name else "${command.name} $rest"
}

/** Whether [text] is no more than a command that is answered in the terminal. */
internal fun List<AgentCommand>.opensMenu(text: String): Boolean = any { it.opensMenu && it.isCalled(text.trim()) }

private const val BETWEEN = "-_:"

private fun String.joined() = filterNot { it in BETWEEN }.lowercase().unmarked()

/**
 * Without what stands over and under its letters. A keyboard for Vietnamese makes "/ré" of the first letters of "/resume",
 * and "/ađ" of those of "/add-dir", before the rest shows that it is another word.
 */
private fun String.unmarked(): String =
    if (all { it.code < 0x80 }) this else Normalizer.normalize(this, Normalizer.Form.NFD).replace(Marks, "").replace('đ', 'd').replace('Đ', 'D')

private val Marks = Regex("\\p{Mn}+")

/** Whether this name, or a word of it, begins with [typed]. What stands between words does not count. */
private fun String.mayBecome(typed: String): Boolean {
    val letters = typed.joined()
    return letters.isNotEmpty() && indices.any { (it == 0 || this[it - 1] in BETWEEN) && substring(it).joined().startsWith(letters) }
}
