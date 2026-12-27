package dev.nyx.android.agent.markdown

/** A run of text with one look. [link] is only set for web addresses. */
data class Span(
    val text: String,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val code: Boolean = false,
    val link: String? = null,
)

sealed interface Block {
    data class Paragraph(val spans: List<Span>) : Block

    data class Heading(val level: Int, val spans: List<Span>) : Block

    /** One item of a list. [marker] is "•" or the number with its dot; [depth] counts from 0. */
    data class Item(val depth: Int, val marker: String, val spans: List<Span>) : Block

    data class Code(val text: String) : Block
}

private val Fence = Regex("""^ {0,3}(`{3,}|~{3,})[^`]*$""")
private val HeadingLine = Regex("""^ {0,3}(#{1,6})\s+(.*?)\s*#*$""")
private val Bullet = Regex("""^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$""")
private val Rule = Regex("""^ {0,3}([-*_])(\s*\1){2,}\s*$""")

/**
 * The part of Markdown that agents write: paragraphs, headings, lists, code, bold, italic and links. A line
 * break stays one, as it does in the terminal. Tables keep their columns by being shown as code. What is not
 * understood is shown as it was written.
 */
fun parseMarkdown(text: String): List<Block> {
    val blocks = mutableListOf<Block>()
    val open = mutableListOf<String>()
    val lines = text.replace("\r\n", "\n").lines()

    fun endParagraph() {
        if (open.isNotEmpty()) blocks += Block.Paragraph(parseInline(open.joinToString("\n")))
        open.clear()
    }

    var at = 0
    while (at < lines.size) {
        val line = lines[at++]
        val fence = Fence.find(line)?.groupValues?.get(1)
        val heading = HeadingLine.find(line)
        val bullet = Bullet.find(line)
        when {
            fence != null -> {
                endParagraph()
                val code = mutableListOf<String>()
                // A message that is still being written may not have its closing fence yet.
                while (at < lines.size && !lines[at].closes(fence)) code += lines[at++]
                at++
                blocks += Block.Code(code.joinToString("\n"))
            }
            line.isTableRow() && lines.getOrNull(at)?.isTableRow() == true -> {
                endParagraph()
                val rows = mutableListOf(line.trim())
                while (at < lines.size && lines[at].isTableRow()) rows += lines[at++].trim()
                blocks += Block.Code(rows.joinToString("\n"))
            }
            line.isBlank() || Rule.matches(line) -> endParagraph()
            heading != null -> {
                endParagraph()
                blocks += Block.Heading(heading.groupValues[1].length, parseInline(heading.groupValues[2]))
            }
            bullet != null -> {
                endParagraph()
                val (indent, mark, first) = bullet.destructured
                val words = mutableListOf(first)
                // Lines set in under the item belong to it.
                while (at < lines.size && lines[at].continuesItem()) words += lines[at++].trim()
                blocks += Block.Item(
                    depth = indent.replace("\t", "    ").length / 2,
                    marker = if (mark[0].isDigit()) mark.dropLast(1) + "." else "•",
                    spans = parseInline(words.joinToString("\n")),
                )
            }
            else -> open += line.trim()
        }
    }
    endParagraph()
    return blocks
}

private fun String.closes(fence: String): Boolean =
    trim().let { it.length >= fence.length && it.all { mark -> mark == fence[0] } }

private fun String.isTableRow(): Boolean = trim().let { it.length > 2 && it.startsWith("|") && it.endsWith("|") }

private fun String.continuesItem(): Boolean =
    startsWith("  ") && isNotBlank() && Bullet.find(this) == null && Fence.find(this) == null
