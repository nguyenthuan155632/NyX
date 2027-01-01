package dev.nyx.android.agent.commands

import dev.nyx.android.link.AgentCommand
import java.text.Normalizer

/** What a name begins with: that of a command, or that of a skill of Codex. */
private const val SIGNS = "/$"

/** Whether [text] is, from its first character, something that may be offered. */
internal fun isCall(text: String): Boolean = text.isNotEmpty() && text[0] in SIGNS

/** What may be the beginning of a command or a skill: its sign, first of all, and nothing after its name. */
internal fun nameTyped(text: String): String? = text.takeIf { isCall(it) && it.none(Char::isWhitespace) }

private fun List<AgentCommand>.with(sign: Char) = filter { it.name.startsWith(sign) }

/**
 * Those with its sign that [typed] may become, in the order of the Mac within each kind: a name that begins with it, then another name
 * or a word of the name that does, then what has it somewhere.
 */
internal fun List<AgentCommand>.like(typed: String): List<AgentCommand> {
    val letters = typed.drop(1).unmarked()
    val these = with(typed.first())
    if (letters.isEmpty()) return these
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
    return these.mapNotNull { command -> rank(command)?.let { it to command } }.sortedBy { it.first }.map { it.second }
}

/**
 * The command that the agent would take [text] for, although it has only a part of its name: with Return it runs what its
 * menu has lit. The Mac refuses such a text by the same rule. Null when the name is whole, or like none.
 *
 * A skill is called only by its whole name, and with more after it a "$" is often only a character, as in "$5 is the price".
 */
internal fun List<AgentCommand>.meantBy(text: String): AgentCommand? {
    val typed = nameTyped(text.trim().takeWhile { !it.isWhitespace() }) ?: return null
    val name = typed.drop(1).ifEmpty { return null }
    val isSkill = typed.first() == '$'
    if (isSkill && (typed != text.trim() || name.isOfShell())) return null
    val names = with(typed.first()).flatMap { command -> (listOf(command.name) + command.aliases).map { it.drop(1) } }
    // Who types what comes after the ":" means that one.
    if (names.any { it == name || (!isSkill && ':' in it && it.substringAfterLast(':') == name) }) return null
    return like(typed).firstOrNull { command -> (listOf(command.name) + command.aliases).any { it.drop(1).mayBecome(name) } }
}

/** [text] with the whole name of [command], ready for what can come after it. */
internal fun completed(command: AgentCommand, text: String): String {
    val rest = text.trim().dropWhile { !it.isWhitespace() }.trim()
    return if (rest.isEmpty() && command.args == null) command.name else "${command.name} $rest"
}

/** Whether [text] is no more than a command that is answered in the terminal. */
internal fun List<AgentCommand>.opensMenu(text: String): Boolean = any { it.opensMenu && it.isCalled(text.trim()) }

/** Whether this stands for something else after a "$": a number, or a variable. */
private fun String.isOfShell() = all { it in '0'..'9' } || uppercase() in Variables

private val Variables = setOf("PATH", "HOME", "USER", "SHELL", "PWD", "TMPDIR", "TEMP", "TMP", "LANG", "TERM", "XDG_CONFIG_HOME")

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
