package dev.nyx.android.agent

import dev.nyx.android.agent.markdown.Block
import dev.nyx.android.agent.markdown.Block.Cell
import dev.nyx.android.agent.markdown.Block.Quote
import dev.nyx.android.agent.markdown.Block.Rule
import dev.nyx.android.agent.markdown.Block.Side
import dev.nyx.android.agent.markdown.Block.Table
import dev.nyx.android.agent.markdown.Block.Code
import dev.nyx.android.agent.markdown.Block.Heading
import dev.nyx.android.agent.markdown.Block.Item
import dev.nyx.android.agent.markdown.Block.Paragraph
import dev.nyx.android.agent.markdown.Span
import dev.nyx.android.agent.markdown.parseInline
import dev.nyx.android.agent.markdown.parseMarkdown
import org.junit.Assert.assertEquals
import org.junit.Test

class MarkdownTest {
    private fun words(text: String) = listOf(Span(text))

    private fun assertBlocks(markdown: String, vararg blocks: Block) = assertEquals(blocks.toList(), parseMarkdown(markdown))

    private fun assertSpans(text: String, vararg spans: Span) = assertEquals(spans.toList(), parseInline(text))

    @Test
    fun `an empty line ends a paragraph, a line break does not`() =
        assertBlocks("One\ntwo\n\n\nThree\n", Paragraph(words("One\ntwo")), Paragraph(words("Three")))

    @Test
    fun `headings and rules`() =
        assertBlocks("## Done ##\ntext\n---\nmore", Heading(2, words("Done")), Paragraph(words("text")), Rule, Paragraph(words("more")))

    @Test
    fun `lists keep their depth, their numbers and their second lines`() = assertBlocks(
        "Steps:\n- one\n  goes on\n  - inner\n2) two\n* three",
        Paragraph(words("Steps:")),
        Item(0, "•", words("one\ngoes on")),
        Item(1, "•", words("inner")),
        Item(0, "2.", words("two")),
        Item(0, "•", words("three")),
    )

    @Test
    fun `code is left as it is written`() = assertBlocks(
        "Run\n```sh\n  a **b**\n\n# c\n```\nend",
        Paragraph(words("Run")),
        Code("  a **b**\n\n# c", "sh"),
        Paragraph(words("end")),
    )

    @Test
    fun `a longer fence holds a shorter one`() = assertBlocks("````\n```\nx\n```\n````", Code("```\nx\n```"))

    @Test
    fun `code that is still being written runs to the end`() = assertBlocks("```kotlin\nval a", Code("val a", "kotlin"))

    @Test
    fun `a table has a side for each column, and as many cells in each row`() = assertBlocks(
        "| a | b | c |\n|---|:-:|--:|\n| `x|y` | 2 |\n| 1 | 2 | 3 | 4 |\nend",
        Table(
            cells("a", "b", "c"),
            listOf(listOf(Cell(listOf(Span("x|y", code = true))), Cell(words("2"), Side.Middle), Cell(emptyList(), Side.End)), cells("1", "2", "3")),
        ),
        Paragraph(words("end")),
    )

    private fun cells(vararg texts: String) = texts.zip(listOf(Side.Start, Side.Middle, Side.End)) { text, side -> Cell(words(text), side) }

    @Test
    fun `bars without a line of dashes are words`() = assertBlocks("a | b\nc | d", Paragraph(words("a | b\nc | d")))

    @Test
    fun `a quote holds blocks of its own`() = assertBlocks(
        "> One\n> - two\n>> three\n\nend",
        Quote(listOf(Paragraph(words("One")), Item(0, "•", words("two")), Quote(listOf(Paragraph(words("three")))))),
        Paragraph(words("end")),
    )

    @Test
    fun `quotes without an end do not go on for ever`() = assertEquals(1, parseMarkdown(">".repeat(20_000)).size)

    @Test
    fun `code and words under an item are set in with it`() = assertBlocks(
        "1. one\n   - inner\n\n   ```\n   x\n     y\n   ```\n\n   more\n\nend",
        Item(0, "1.", words("one")),
        Item(1, "•", words("inner")),
        Code("x\n  y", depth = 1),
        Paragraph(words("more"), depth = 1),
        Paragraph(words("end")),
    )

    @Test
    fun `an address that is written out is a link, without the end of the sentence`() {
        assertSpans("See https://a.dev/x?y=1. Or", Span("See "), Span("https://a.dev/x?y=1", link = "https://a.dev/x?y=1"), Span(". Or"))
        assertSpans("**https://a.dev**", Span("https://a.dev", bold = true, link = "https://a.dev"))
    }

    @Test
    fun `nothing gives nothing`() = assertBlocks("  \n\n")

    @Test
    fun `bold, italic and both`() = assertSpans(
        "a **b** *c* __d__ _e_ ***f***",
        Span("a "),
        Span("b", bold = true),
        Span(" "),
        Span("c", italic = true),
        Span(" "),
        Span("d", bold = true),
        Span(" "),
        Span("e", italic = true),
        Span(" "),
        Span("f", bold = true, italic = true),
    )

    @Test
    fun `one inside the other`() = assertSpans(
        "**a *b*** c",
        Span("a ", bold = true),
        Span("b", bold = true, italic = true),
        Span(" c"),
    )

    @Test
    fun `code inside a sentence, with ticks of its own`() = assertSpans(
        "`a*b*` and `` `c` ``",
        Span("a*b*", code = true),
        Span(" and "),
        Span("`c`", code = true),
    )

    @Test
    fun `marks that mean nothing stay`() {
        for (text in listOf("2 * 3 * 4", "a snake_case_name", "**open", "a ` b", "5*", "*", "[x] done", "[a](b.md)")) {
            assertSpans(text, Span(text))
        }
    }

    @Test
    fun `a mark in code closes nothing`() =
        assertSpans("**a `**` b**", Span("a ", bold = true), Span("**", bold = true, code = true), Span(" b", bold = true))

    @Test
    fun `an escaped mark is a letter`() = assertSpans("\\*a\\* C:\\dir", Span("*a* C:\\dir"))

    @Test
    fun `only web addresses become links`() {
        assertSpans("see [the **docs**](https://a.dev/x_(y)).", Span("see "),
            Span("the ", link = "https://a.dev/x_(y)"), Span("docs", bold = true, link = "https://a.dev/x_(y)"), Span("."))
        assertSpans("[a](javascript:alert)", Span("[a](javascript:alert)"))
    }
}
