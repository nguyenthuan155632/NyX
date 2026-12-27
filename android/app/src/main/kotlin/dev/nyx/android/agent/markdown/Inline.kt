package dev.nyx.android.agent.markdown

private const val ESCAPABLE = "\\`*_[]()#+-.!~|<>{}"
private val Link = Regex("""\[([^\[\]]+)]\((https?://[^\s()]+(?:\([^\s()]*\)[^\s()]*)*)\)""")

/** An address that is written out. What ends a sentence is not part of it. */
private val Address = Regex("""https?://[^\s<>"`|]*[^\s<>"`|.,;:!?'*_)\]]""")

/** Splits a paragraph into runs of one look each. A mark without its partner is shown as it is. */
fun parseInline(text: String): List<Span> {
    val spans = mutableListOf<Span>()
    read(text, Span(""), spans)
    return spans
}

private fun read(text: String, look: Span, into: MutableList<Span>) {
    val plain = StringBuilder()

    fun endPlain() {
        if (plain.isNotEmpty()) into += look.copy(text = plain.toString())
        plain.clear()
    }

    var at = 0
    while (at < text.length) {
        val char = text[at]
        when (char) {
            '\\' -> if (at + 1 < text.length && text[at + 1] in ESCAPABLE) {
                plain.append(text[at + 1])
                at += 2
                continue
            }
            '`' -> {
                val run = text.runAt(at)
                val end = text.closingTicks(at + run, run)
                if (end >= 0) {
                    endPlain()
                    into += look.copy(text = text.substring(at + run, end).unpadded(), code = true)
                    at = end + run
                } else {
                    plain.append(text, at, at + run)
                    at += run
                }
                continue
            }
            '*', '_' -> {
                val size = text.runAt(at).coerceAtMost(3)
                val end = if (text.opens(at, size)) text.closing(at, size) else -1
                if (end >= 0) {
                    endPlain()
                    val inner = look.copy(bold = look.bold || size >= 2, italic = look.italic || size != 2)
                    read(text.substring(at + size, end), inner, into)
                    at = end + size
                } else {
                    val run = text.runAt(at)
                    plain.append(text, at, at + run)
                    at += run
                }
                continue
            }
            '[' -> {
                val link = Link.matchAt(text, at)
                if (link != null) {
                    endPlain()
                    read(link.groupValues[1], look.copy(link = link.groupValues[2]), into)
                    at = link.range.last + 1
                    continue
                }
            }
            'h' -> {
                val address = if (look.link == null && text.getOrNull(at - 1)?.isLetterOrDigit() != true) Address.matchAt(text, at) else null
                if (address != null) {
                    endPlain()
                    into += look.copy(text = address.value, link = address.value)
                    at = address.range.last + 1
                    continue
                }
            }
        }
        plain.append(char)
        at++
    }
    endPlain()
}

/** How many times the mark at [at] is repeated. */
private fun String.runAt(at: Int): Int {
    var end = at
    while (end < length && this[end] == this[at]) end++
    return end - at
}

private fun String.closingTicks(from: Int, size: Int): Int {
    var at = indexOf('`', from)
    while (at >= 0) {
        val run = runAt(at)
        if (run == size) return at
        at = indexOf('`', at + run)
    }
    return -1
}

/** Code that itself begins or ends with a tick is written with a space around it. */
private fun String.unpadded(): String =
    if (length > 2 && startsWith(" ") && endsWith(" ") && isNotBlank()) substring(1, length - 1) else this

/** "2 * 3" and "snake_case" hold marks that mean nothing. */
private fun String.opens(at: Int, size: Int): Boolean {
    val next = getOrNull(at + size) ?: return false
    if (next.isWhitespace()) return false
    return this[at] == '*' || getOrNull(at - 1)?.isLetterOrDigit() != true
}

/** Where the mark of [size] that opened at [open] is closed, or -1. Marks inside code do not count. */
private fun String.closing(open: Int, size: Int): Int {
    val mark = this[open]
    var at = open + size
    while (at < length) {
        val char = this[at]
        when {
            char == '\\' -> at += 2
            char == '`' -> {
                val run = runAt(at)
                val end = closingTicks(at + run, run)
                at = if (end >= 0) end + run else at + run
            }
            char == mark -> {
                val run = runAt(at)
                val end = at + run - size
                val closes = run >= size && !this[at - 1].isWhitespace() &&
                    (run == size || run == 3) &&
                    (mark == '*' || getOrNull(at + run)?.isLetterOrDigit() != true)
                if (closes) return end
                at += run
            }
            else -> at++
        }
    }
    return -1
}
