package dev.nyx.android.diff

import dev.nyx.android.diff.Token.Call
import dev.nyx.android.diff.Token.Comment
import dev.nyx.android.diff.Token.Keyword
import dev.nyx.android.diff.Token.Number
import dev.nyx.android.diff.Token.Text
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TokenizerTest {
    private fun words(language: Language, line: String, open: Stretch? = null): List<Pair<String, Token>> =
        language.colour(line, open).spans.map { line.substring(it.start, it.end) to it.token }

    @Test
    fun `a line of TypeScript`() {
        assertEquals(
            listOf("return" to Keyword, "post" to Call, "'/auth/refresh'" to Text, "1" to Number),
            words(Language.Script, "  return post('/auth/refresh', { retry: 1 })"),
        )
        assertEquals(
            listOf("const" to Keyword, "15" to Number, "60_000" to Number, "// a day's work" to Comment),
            words(Language.Script, "const ttl = 15 * 60_000 // a day's work"),
        )
    }

    @Test
    fun `an escaped quote does not end a string`() {
        assertEquals(listOf(""""a \" b"""" to Text), words(Language.Json, """"a \" b","""))
        assertEquals(listOf(""""a\\"""" to Text, "true" to Keyword), words(Language.Json, """"a\\": true"""))
    }

    @Test
    fun `a string without an end stays on its line, a comment goes on`() {
        assertNull(Language.Go.colour("x := \"open").open)

        val first = Language.Go.colour("a /* begins")
        assertEquals(listOf("ends */" to Comment, "return" to Keyword), words(Language.Go, "ends */ return", first.open))
        assertNull(Language.Go.colour("ends */ return", first.open).open)
        val between = Language.Go.colour("func not a word", first.open)
        assertEquals(listOf(Span(0, 15, Comment)), between.spans)
        assertEquals(first.open, between.open)
    }

    @Test
    fun `a block that ends on its line leaves nothing open`() {
        assertNull(Language.Rust.colour("/* one */ let").open)
        assertEquals(listOf("/* one */" to Comment, "let" to Keyword), words(Language.Rust, "/* one */ let"))
        // The opening mark alone does not close itself.
        assertEquals(listOf("/*/" to Comment), words(Language.Rust, "/*/"))
    }

    @Test
    fun `Rust has lifetimes and macros`() {
        assertEquals(
            listOf("fn" to Keyword, "'x'" to Text, "'\\n'" to Text, "println!".dropLast(1) to Call),
            words(Language.Rust, "fn a<'a>(b: &'a str) 'x' '\\n' println!(").filter { it.first != "a" },
        )
    }

    @Test
    fun `numbers with points and ranges without`() {
        assertEquals(listOf("1.5" to Number), words(Language.Kotlin, "1.5"))
        assertEquals(listOf("0" to Number, "5" to Number), words(Language.Kotlin, "0..5"))
        assertEquals(listOf("0xFF_u8" to Number), words(Language.Rust, "0xFF_u8"))
        assertEquals(emptyList<Any>(), words(Language.Kotlin, "abc123"))
    }

    @Test
    fun `Python has long strings over lines`() {
        val first = Language.Python.colour("def a(): \"\"\"Says")
        assertEquals(Text, first.spans.last().token)
        assertEquals(listOf("so.\"\"\"" to Text, "# done" to Comment), words(Language.Python, "so.\"\"\" # done", first.open))
    }

    @Test
    fun `a hash inside of a word of a shell is no comment`() {
        assertEquals(
            listOf("echo" to Keyword, "# say it" to Comment),
            words(Language.Shell, "echo \${name#pre} # say it"),
        )
    }

    @Test
    fun `TOML has tables`() {
        assertEquals(listOf("[package]" to Call), words(Language.Toml, "[package]"))
        assertEquals(listOf("\"nyx\"" to Text, "# name" to Comment), words(Language.Toml, "name = \"nyx\" # name"))
    }

    @Test
    fun `Markdown has headings, code and fences`() {
        assertEquals(listOf("## Keys" to Keyword), words(Language.Markdown, "## Keys"))
        assertEquals(listOf("`a`" to Text, "`b`" to Text), words(Language.Markdown, "The `a` and `b`"))
        val fence = Language.Markdown.colour("```sh")
        assertEquals(listOf("# no heading" to Text), words(Language.Markdown, "# no heading", fence.open))
        assertNull(Language.Markdown.colour("```", fence.open).open)
    }

    @Test
    fun `the language follows from the name of the file`() {
        assertEquals(Language.Script, languageOf("src/pay/form.tsx"))
        assertEquals(Language.Kotlin, languageOf("build.gradle.kts"))
        assertEquals(Language.Toml, languageOf("Cargo.lock"))
        assertNull(languageOf("LICENSE"))
        assertNull(languageOf("a.b/README"))
    }

    @Test
    fun `no line makes a span outside of itself`() {
        val lines = listOf("", "\\", "\"\\", "'", "`\\", "/*", "*/", "'''", "\"\"\"", "@#\$%", "é漢字(\"漢\")", "1.", "\$")
        for (language in Language.entries) {
            var open: Stretch? = null
            for (line in lines) {
                val coloured = language.colour(line, open)
                open = coloured.open
                var end = 0
                for (span in coloured.spans) {
                    assert(span.start >= end && span.end > span.start && span.end <= line.length) { "$language $line" }
                    end = span.end
                }
            }
        }
    }
}
