package dev.nyx.android.link

/**
 * A prompt that was sent through Pilot, see "What is shared" in docs/pilot.md: the words of the person, and what they
 * pointed at.
 */
data class PilotPrompt(val words: String, val targets: List<Target>) {
    /** What was pointed at. [quote] is its text without the marks of a quote. */
    data class Target(
        val letter: Char,
        val kind: Kind,
        /** Where it is: a file and its lines, or an element and its site. Of a terminal its first words. */
        val label: String?,
        val quote: String,
        /** What is said of the quote, such as "cut here: 20 more characters are not shared". */
        val note: String? = null,
        /** How an element of a page looks, when there are two to be told apart. */
        val styles: List<String> = emptyList(),
    ) {
        /** One line that tells which it is. */
        val line: String get() = quote.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() } ?: note ?: label.orEmpty()
    }

    enum class Kind(internal val written: String) { Terminal("terminal"), Editor("editor"), Diff("git diff"), Web("web") }

    /** All of it in one line. */
    val preview: String get() = words.ifEmpty { targets.first().line }

    companion object {
        private const val SEPARATOR = " · "
        private const val STYLES = "Computed styles:"
        private val Head = Regex("^Target ([AB]) · (${Kind.entries.joinToString("|") { it.written }})(?:$SEPARATOR(.+))?$")
        private val Note = Regex("""^\[((?:not shared: |cut here: |part of |left out: ).+)]$""")
        private val Pointing = Regex("""^To highlight ([AB]) while explaining, run nyx pilot point p_[0-9a-z]+ "short label"$""")

        /** Claude Code begins what it says with it. */
        private val Bullet = Regex("^\\s*⏺\\s+")

        /** Null when [text] is not such a prompt from its first target to its end. */
        fun of(text: String): PilotPrompt? {
            if ("Target " !in text) return null
            val lines = text.trimEnd().lines()
            val first = lines.indices.firstOrNull { (it == 0 || lines[it - 1].isEmpty()) && Head.matches(lines[it]) } ?: return null
            return Reader(lines, first).targets()?.let { PilotPrompt(lines.take(first).joinToString("\n").trim(), it) }
        }

        /** [text], or what it says in short when it is such a prompt. */
        fun preview(text: String): String = of(text)?.preview ?: text
    }

    private class Reader(private val lines: List<String>, private var at: Int) {
        private val line: String? get() = lines.getOrNull(at)

        fun targets(): List<Target>? {
            val found = mutableListOf<Target>()
            while (true) {
                val target = target() ?: return null
                if (found.lastOrNull()?.let { it.letter >= target.letter } == true) return null
                found += target
                if (line == null) return found
                // An empty line, and the next one.
                if (line != "") return null
                at++
            }
        }

        private fun target(): Target? {
            val (letter, word, label) = line?.let(Head::matchEntire)?.destructured ?: return null
            at++
            val kind = Kind.entries.first { it.written == word }
            val quote = quoted().joinToString("\n")
            val note = line?.let(Note::matchEntire)?.groupValues?.get(1)?.also { at++ }
            val styles = if (line == STYLES) quoted(skip = 1) else emptyList()
            line?.let(Pointing::matchEntire)?.let { if (it.groupValues[1] != letter) return null else at++ }
            fun String.said() = if (kind == Kind.Terminal) replaceFirst(Bullet, "") else this
            return Target(letter.single(), kind, label.said().ifEmpty { null }, quote.said(), note, styles)
        }

        private fun quoted(skip: Int = 0): List<String> {
            at += skip
            return buildList {
                while (true) {
                    val quote = line?.takeIf { it == ">" || it.startsWith("> ") } ?: break
                    add(quote.drop(2))
                    at++
                }
            }
        }
    }
}
