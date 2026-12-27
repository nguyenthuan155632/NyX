package dev.nyx.android.agent.markdown

private val Fence = Regex("""^( *)(`{3,}|~{3,})\s*([^\s`]*)[^`]*$""")
private val HeadingLine = Regex("""^ {0,3}(#{1,6})\s+(.*?)\s*#*$""")
private val Bullet = Regex("""^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$""")
private val Rule = Regex("""^ {0,3}([-*_])(\s*\1){2,}\s*$""")
private val QuoteLine = Regex("""^ {0,3}> ?""")

/** Quotes inside of quotes. What is deeper is shown as it is written. */
private const val DEEPEST = 6

/**
 * The part of Markdown that agents write: paragraphs, headings, lists, quotes, tables, code, bold, italic and
 * links. A line break stays one, as it does in the terminal. What is not understood is shown as it was written.
 */
fun parseMarkdown(text: String): List<Block> = Reader(text.replace("\r\n", "\n").lines(), 0).read()

private class Reader(private val lines: List<String>, private val quoted: Int) {
    private val blocks = mutableListOf<Block>()

    /** The lines of the paragraph that is being read, and how deep it is set in. */
    private val open = mutableListOf<String>()
    private var openDepth = 0

    /** How far each of the lists is set in that the next line may belong to. */
    private val lists = mutableListOf<Int>()
    private var at = 0

    fun read(): List<Block> {
        while (at < lines.size) line(lines[at])
        endParagraph()
        return blocks
    }

    private fun line(line: String) {
        val indent = line.indent()
        // Text at the edge ends the lists above it.
        if (line.isNotBlank() && indent < 2 && Bullet.find(line) == null) lists.clear()
        val fence = Fence.find(line)?.takeIf { indent <= 3 || lists.isNotEmpty() }
        val heading = HeadingLine.find(line)
        val bullet = Bullet.find(line)
        val table = readTable(lines, at)
        when {
            fence != null -> code(fence, depthAt(indent))
            table != null -> {
                add(table.first)
                at += table.second
            }
            line.isBlank() -> skip { endParagraph() }
            Rule.matches(line) -> skip { add(Block.Rule) }
            heading != null -> skip { add(Block.Heading(heading.groupValues[1].length, parseInline(heading.groupValues[2]))) }
            quoted < DEEPEST && QuoteLine.containsMatchIn(line) -> quote()
            bullet != null -> item(bullet, indent)
            else -> skip {
                if (open.isEmpty()) openDepth = depthAt(indent)
                open += line.trim()
            }
        }
    }

    private inline fun skip(then: () -> Unit) {
        at++
        then()
    }

    private fun add(block: Block) {
        endParagraph()
        blocks += block
    }

    private fun endParagraph() {
        if (open.isNotEmpty()) blocks += Block.Paragraph(parseInline(open.joinToString("\n")), openDepth)
        open.clear()
    }

    private fun depthAt(indent: Int) = if (indent < 2) 0 else lists.count { it < indent }

    private fun code(fence: MatchResult, depth: Int) {
        val (indent, marks, language) = fence.destructured
        val code = mutableListOf<String>()
        at++
        // A message that is still being written may not have its closing fence yet.
        while (at < lines.size && !lines[at].closes(marks)) code += lines[at++].withoutIndent(indent.length)
        at++
        add(Block.Code(code.joinToString("\n"), language.ifEmpty { null }, depth))
    }

    private fun quote() {
        val inside = mutableListOf<String>()
        while (at < lines.size && QuoteLine.containsMatchIn(lines[at])) inside += lines[at++].replaceFirst(QuoteLine, "")
        add(Block.Quote(Reader(inside, quoted + 1).read()))
    }

    private fun item(bullet: MatchResult, indent: Int) {
        val (_, mark, first) = bullet.destructured
        val words = mutableListOf(first)
        at++
        // Lines set in under the item belong to it.
        while (at < lines.size && lines[at].continuesItem()) words += lines[at++].trim()
        while (lists.isNotEmpty() && lists.last() >= indent) lists.removeAt(lists.lastIndex)
        add(Block.Item(lists.size, if (mark[0].isDigit()) mark.dropLast(1) + "." else "•", parseInline(words.joinToString("\n"))))
        lists += indent
    }
}

private fun readTable(lines: List<String>, at: Int) =
    if ('|' in lines[at]) readTable(lines.subList(at, lines.size)) else null

private fun String.indent(): Int = takeWhile { it.isWhitespace() }.sumOf { if (it == '\t') 4L else 1L }.toInt()

private fun String.withoutIndent(most: Int): String = drop(takeWhile { it == ' ' }.length.coerceAtMost(most))

private fun String.closes(fence: String): Boolean =
    trim().let { it.length >= fence.length && it.all { mark -> mark == fence[0] } }

private fun String.continuesItem(): Boolean =
    startsWith("  ") && isNotBlank() && Bullet.find(this) == null && Fence.find(this) == null
