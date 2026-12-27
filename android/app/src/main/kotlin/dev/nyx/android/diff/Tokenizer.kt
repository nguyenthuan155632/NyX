package dev.nyx.android.diff

enum class Token { Keyword, Call, Text, Number, Comment }

/** The letters from [start] up to [end], without it, are a [token]. */
data class Span(val start: Int, val end: Int, val token: Token)

/** The spans of a line, and the stretch that goes on in the next one. */
class Coloured(val spans: List<Span>, val open: Stretch?)

/** Colours [text], one line, which begins inside of [open]. */
fun Language.colour(text: String, open: Stretch? = null): Coloured =
    if (this == Language.Markdown) markdown(text, open) else Scanner(this, text).run(open)

private class Scanner(private val language: Language, private val text: String) {
    private val spans = mutableListOf<Span>()
    private var at = 0

    fun run(open: Stretch?): Coloured {
        var goesOn = open?.let { finish(it, from = 0, searchFrom = 0) }
        while (at < text.length && goesOn == null) {
            val letter = text[at]
            val stretch = language.stretches.find { text.startsWith(it.open, at) }
            when {
                isComment() -> add(at, text.length, Token.Comment)
                stretch != null -> goesOn = finish(stretch, at, at + stretch.open.length)
                letter == '\'' && language == Language.Rust -> letterOrLifetime()
                letter == '[' && language == Language.Toml && text.isBlank(before = at) -> table()
                letter.isDigit() -> number()
                letter.isNameStart() -> name()
                else -> at++
            }
        }
        return Coloured(spans, goesOn)
    }

    private fun add(from: Int, to: Int, token: Token) {
        if (to > from) spans += Span(from, to, token)
        at = to
    }

    /** Colours to the end of [stretch]. Returns it when it goes on in the next line. */
    private fun finish(stretch: Stretch, from: Int, searchFrom: Int): Stretch? {
        var i = searchFrom
        while (i < text.length) {
            if (stretch.escapes && text[i] == '\\') {
                i += 2
            } else if (text.startsWith(stretch.close, i)) {
                add(from, i + stretch.close.length, stretch.token)
                return null
            } else {
                i++
            }
        }
        add(from, text.length, stretch.token)
        return stretch.takeIf { it.lines }
    }

    /** In a shell a # inside of a word, as in `${name#prefix}`, is none. */
    private fun isComment(): Boolean = language.comments.any { text.startsWith(it, at) } &&
        (language != Language.Shell || at == 0 || text[at - 1].isWhitespace())

    /** `'a'` is a letter, `'a` alone the name of a lifetime. */
    private fun letterOrLifetime() {
        val end = RustLetter.matchAt(text, at)?.range?.last
        if (end != null) add(at, end + 1, Token.Text) else at++
    }

    private fun table() = add(at, text.indexOf('#', at).let { if (it < 0) text.length else it }, Token.Call)

    private fun number() {
        var end = at + 1
        while (end < text.length && (text[end].isNamePart() || isPoint(end))) end++
        add(at, end, Token.Number)
    }

    /** A point between digits. In `0..5` there is none. */
    private fun isPoint(i: Int) = text[i] == '.' && text.getOrNull(i + 1)?.isDigit() == true

    private fun name() {
        var end = at + 1
        while (end < text.length && text[end].isNamePart()) end++
        val called = text.startsWith("(", end) || language == Language.Rust && text.startsWith("!(", end)
        when {
            text.substring(at, end) in language.keywords -> add(at, end, Token.Keyword)
            language.calls && called -> add(at, end, Token.Call)
            else -> at = end
        }
    }
}

private val RustLetter = Regex("""'(\\[^']+|\\'|[^'\\])'""")

private fun Char.isNameStart() = isLetter() || this == '_' || this == '$'
private fun Char.isNamePart() = isLetterOrDigit() || this == '_' || this == '$'
private fun String.isBlank(before: Int) = (0 until before).all { this[it].isWhitespace() }

private val Fence = Stretch("```", "```", Token.Text, lines = true)
private val MarkdownCode = Regex("`[^`]+`")

private fun markdown(text: String, open: Stretch?): Coloured {
    val line = text.trimStart()
    fun whole(token: Token, goesOn: Stretch?) =
        Coloured(if (text.isEmpty()) emptyList() else listOf(Span(0, text.length, token)), goesOn)
    return when {
        line.startsWith("```") -> whole(Token.Text, if (open == null) Fence else null)
        open != null -> whole(Token.Text, open)
        line.startsWith("#") -> whole(Token.Keyword, null)
        line.startsWith(">") -> whole(Token.Comment, null)
        else -> Coloured(
            MarkdownCode.findAll(text).map { Span(it.range.first, it.range.last + 1, Token.Text) }.toList(),
            null,
        )
    }
}
