package dev.nyx.android.link.fake

import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermCursor
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen

/** The text of one pane and what typing does to it. Knows nothing of time or of the link. */
class FakeShell(pane: Pane?) {
    enum class Effect { None, Exit, Fail }

    private val output = ArrayDeque<TermLine>()
    private var input = ""
    private var revision = 0L

    /** How many rows have been dropped for good from the start of [output]. */
    private var dropped = 0L
    private var ticks = 0

    var cols = 51
        private set
    var rows = 24
        private set

    /** The server prints by itself until it is stopped. */
    var printing = pane?.name == "dev server"
        private set

    init {
        output += when {
            printing -> earlierWork() + earlierRequests() + SampleTerminal.devServer
            pane?.kind == Pane.Kind.Agent -> SampleTerminal.agentPane
            pane?.name == "shell" && pane.id == 13L -> SampleTerminal.shell
            else -> emptyList()
        }
    }

    fun resize(cols: Int, rows: Int) {
        this.cols = cols
        this.rows = rows
        dropped = 0
        revision++
    }

    /** Another line of the server log. */
    fun tick(time: String) {
        if (printing) print(term(SampleTerminal.serverLine(time, ticks++ % 60)))
    }

    fun type(text: String) {
        input += text
        revision++
    }

    fun key(key: TermKey, ctrl: Boolean): Effect {
        when {
            ctrl && key.name.equals("c", ignoreCase = true) -> {
                enter("^C")
                printing = false
            }
            ctrl && key.name.equals("l", ignoreCase = true) -> clear()
            ctrl && key.name.equals("u", ignoreCase = true) -> input = ""
            key == TermKey.Backspace -> input = input.dropLast(1)
            key == TermKey.Enter -> return run(input.trim())
        }
        revision++
        return Effect.None
    }

    private fun run(command: String): Effect {
        enter()
        when (command) {
            "" -> Unit
            "clear" -> clear()
            "exit" -> return Effect.Exit
            "exit 127" -> {
                output.clear()
                output += SampleTerminal.failed
                return Effect.Fail
            }
            "styles" -> SampleTerminal.styles.forEach(::print)
            "ls" -> print(term("{b:docs}   package.json  {b:src}   tsconfig.json"))
            else -> print(term("{r:zsh: command not found:} ${command.substringBefore(' ')}"))
        }
        revision++
        return Effect.None
    }

    private fun enter(suffix: String = "") {
        if (!printing || input.isNotEmpty() || suffix.isNotEmpty()) print(inputLine(suffix))
        input = ""
    }

    private fun clear() {
        output.clear()
        input = ""
    }

    private fun print(line: TermLine) {
        output += line
        while (output.size > MOST_LINES) dropped += output.removeFirst().wrap(cols).size
        revision++
    }

    private fun inputLine(suffix: String = ""): TermLine {
        val typed = TermRun(input + suffix)
        return if (printing) TermLine(listOf(typed)) else TermLine(term(SampleTerminal.PROMPT).runs + typed)
    }

    private fun allRows(): List<TermLine> = output.flatMap { it.wrap(cols) } + inputLine().wrap(cols)

    fun screen(prompt: Boolean = true): TermScreen {
        val all = if (prompt) allRows() else output.flatMap { it.wrap(cols) }
        val above = (all.size - rows).coerceAtLeast(0)
        val visible = all.drop(above)
        return TermScreen(
            cols = cols,
            rows = rows,
            lines = visible,
            cursor = TermCursor(
                row = (visible.size - 1).coerceAtLeast(0),
                col = visible.lastOrNull()?.runs.orEmpty().sumOf { it.text.length }.coerceAtMost(cols - 1),
                visible = prompt,
            ),
            historySize = above,
            top = dropped + above,
            revision = revision,
            pictures = picturesIn(visible),
        )
    }

    fun history(before: Long, count: Int): TermHistory {
        val all = allRows()
        val above = (all.size - rows).coerceAtLeast(0)
        val end = (before - dropped).coerceIn(0, above.toLong()).toInt()
        val first = (end - count).coerceAtLeast(0)
        val lines = all.subList(first, end)
        return TermHistory(dropped + first, lines, picturesIn(lines))
    }

    /** They hang on the line of their frame, wherever that is by now. */
    private fun picturesIn(lines: List<TermLine>): List<TermPicture> {
        val row = lines.indexOfFirst { it === SampleTerminal.frame }
        return if (row < 0) emptyList() else SampleTerminal.pictures.map { it.copy(row = it.row + row) }
    }

    /** Far above: colours, signs and wide letters, as much as a long day leaves behind. */
    private fun earlierWork() = List(15) { SampleTerminal.styles + SampleTerminal.agentWork }.flatten()

    private fun earlierRequests() = (0 until 180).map { minute ->
        term(SampleTerminal.serverLine("%02d:%02d:07".format(11 + minute / 60, minute % 60), minute % 60))
    }

    private companion object {
        const val MOST_LINES = 2_000
    }
}
