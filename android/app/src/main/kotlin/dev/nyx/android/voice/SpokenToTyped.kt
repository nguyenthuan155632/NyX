package dev.nyx.android.voice

/**
 * A spoken command as it is typed: "git commit dash m quote fix it quote" is `git commit -m "fix it"`.
 *
 * - "dash" begins an option and "dash dash" a long one. "hyphen" joins: "log hyphen in" is `log-in`.
 * - "dot", "slash", "underscore", "equals" and "colon" join the words on both sides, but not to the command
 *   itself: "cd slash tmp" is `cd /tmp`. "dot dot" and "dot slash" begin a path, and a last "dot" stands
 *   alone, as in `git add .`.
 * - "tilde" and "dollar" begin a word. "pipe" and "star" stand alone.
 * - "quote" and "single quote" open and close. What is between them stays as it was said.
 *
 * It never adds a line break: Return is for the user to press.
 */
fun spokenToTyped(spoken: String): String {
    val words = spoken.replace(Regex("[“”„]"), " \" ").replace(Regex("""(?<=\s|^)"|"(?=\s|$)"""), " \" ")
        .replace('’', '\'')
        .split(Regex("\\s+"))
        .filter { it.isNotEmpty() }
        .dropFinalStop()
    return Typing(words).run()
}

private class Typing(private val words: List<String>) {
    private val out = StringBuilder()
    private var at = 0

    /** The next word goes right behind the last one. */
    private var glued = true

    /** Only the command itself has been typed: what follows is a word of its own. */
    private var atCommand = false

    /** The next word is a command: the first one, or one after a pipe. */
    private var startsCommand = true

    /** The quote that is open. */
    private var open: Char? = null

    private fun next(ahead: Int = 0) = words.getOrNull(at + ahead)?.lowercase()

    fun run(): String {
        while (at < words.size) {
            val quote = quoteHere()
            when {
                quote != null -> quote(quote)
                open != null -> word(words[at++])
                else -> symbolOrWord()
            }
        }
        // A quote the speaker forgot to close would leave the shell waiting for more.
        open?.let(out::append)
        return out.toString()
    }

    private fun quoteHere(): Char? = when {
        next() == "\"" -> '"'.also { at++ }
        next() == "quote" || next() == "unquote" -> '"'.also { at++ }
        next() in setOf("open", "close", "end", "double") && next(1) == "quote" -> '"'.also { at += 2 }
        next() == "single" && next(1) == "quote" -> '\''.also { at += 2 }
        else -> null
    }

    private fun quote(mark: Char) {
        if (open == mark) {
            out.append(mark)
            open = null
            glued = false
        } else if (open == null) {
            begin(mark.toString())
            open = mark
        } else {
            word(mark.toString())
        }
    }

    private fun symbolOrWord() {
        when (val word = next()) {
            "dash" -> {
                at++
                val long = next() == "dash"
                if (long) at++
                begin(if (long) "--" else "-")
            }
            "hyphen" -> join("-")
            "dot" -> {
                val path = next(1) == "dot" || next(1) == "slash"
                val alone = next(1) == null || next(1) == "pipe"
                if ((path || alone) && !glued) begin(".").also { at++ } else join(".")
            }
            "slash" -> join("/")
            "backslash" -> join("\\")
            "underscore" -> join("_")
            "equals" -> join("=")
            "colon" -> join(":")
            "tilde" -> begin("~").also { at++ }
            "dollar" -> begin("$").also { at++ }
            "star" -> {
                begin("*")
                glued = false
                at++
            }
            "pipe" -> {
                begin("|")
                glued = false
                // A command follows, as at the very beginning.
                startsCommand = true
                at++
            }
            else -> {
                val said = words[at++]
                word(if (out.isEmpty() && said.isSentenceCase()) word.orEmpty() else said)
                atCommand = startsCommand
                startsCommand = false
            }
        }
    }

    private fun word(text: String) {
        if (!glued && out.isNotEmpty()) out.append(' ')
        out.append(text)
        glued = false
    }

    /** A symbol at the start of a word, whose rest follows. */
    private fun begin(symbol: String) {
        word(symbol)
        glued = true
        atCommand = false
        startsCommand = false
    }

    private fun join(symbol: String) {
        if (atCommand) begin(symbol) else {
            out.append(symbol)
            glued = true
            startsCommand = false
        }
        at++
    }
}

/** Speech comes with a capital at the start of the sentence, commands do not. */
private fun String.isSentenceCase() = first().isUpperCase() && drop(1).none { it.isUpperCase() }

/** And with a full stop at its end. */
private fun List<String>.dropFinalStop(): List<String> {
    val last = lastOrNull() ?: return this
    if (last.length < 2 || !last.endsWith('.') || last.endsWith("..")) return this
    return dropLast(1) + last.dropLast(1)
}
