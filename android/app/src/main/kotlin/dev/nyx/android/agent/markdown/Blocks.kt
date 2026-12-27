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
    /** [depth] says under how many lists it is set in. */
    data class Paragraph(val spans: List<Span>, val depth: Int = 0) : Block

    data class Heading(val level: Int, val spans: List<Span>) : Block

    /** One item of a list. [marker] is "•" or the number with its dot; [depth] counts from 0. */
    data class Item(val depth: Int, val marker: String, val spans: List<Span>) : Block

    /** [language] is what stands behind the fence, such as "kotlin". */
    data class Code(val text: String, val language: String? = null, val depth: Int = 0) : Block

    data class Quote(val blocks: List<Block>) : Block

    /** Every row has as many cells as [header]. */
    data class Table(val header: List<Cell>, val rows: List<List<Cell>>) : Block

    data class Cell(val spans: List<Span>, val side: Side = Side.Start)

    enum class Side { Start, Middle, End }

    data object Rule : Block
}
