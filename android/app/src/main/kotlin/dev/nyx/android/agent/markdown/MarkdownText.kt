package dev.nyx.android.agent.markdown

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.AgentType
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.Space
import dev.nyx.android.words.plainSymbols

/** How far each list is set in. */
private val Step = 22.dp

/** Whether symbols are shown as letters. Not where a text is selected: what is copied keeps what it was made of. */
internal val LocalPlainSymbols = staticCompositionLocalOf { true }

/** An answer as a document. With [exact] its symbols stay what they are, to be selected and copied. */
@Composable
fun MarkdownText(markdown: String, modifier: Modifier = Modifier, exact: Boolean = false) {
    val blocks = remember(markdown) { Documents.of(markdown) }
    CompositionLocalProvider(LocalPlainSymbols provides !exact) {
        Column(modifier) { Blocks(blocks, Nyx.colors.ink) }
    }
}

@Composable
private fun Blocks(blocks: List<Block>, color: Color): Unit = blocks.forEachIndexed { index, block ->
    if (index > 0) Spacer(Modifier.height(spaceBetween(blocks[index - 1], block)))
    OneBlock(block, color)
}

/** One block of an answer. A list shows each in a row of its own, with [spaceBetween] them. */
@Composable
internal fun OneBlock(block: Block, color: Color = Nyx.colors.ink) {
    when (block) {
        is Block.Paragraph -> Words(block.spans, AgentType.reading, color, Modifier.setIn(block.depth))
        is Block.Heading -> Words(block.spans, headingStyle(block.level), color, Modifier.semantics { heading() })
        is Block.Item -> Row(Modifier.setIn(block.depth)) {
            Text(
                block.marker,
                Modifier.widthIn(min = Step).padding(end = 6.dp),
                style = AgentType.reading,
                color = Nyx.colors.muted,
            )
            Words(block.spans, AgentType.reading, color, Modifier.weight(1f))
        }
        is Block.Code -> CodeBox(block.text, block.language, Modifier.setIn(block.depth))
        is Block.Quote -> Quote { Blocks(block.blocks, Nyx.colors.muted) }
        is Block.Table -> TableBox(block)
        Block.Rule -> Divider(Modifier.padding(vertical = Space.s8))
    }
}

private fun Modifier.setIn(depth: Int) = padding(start = Step * depth.coerceAtMost(4))

internal fun spaceBetween(above: Block, below: Block): Dp = when {
    below is Block.Heading -> 22.dp
    above is Block.Heading -> 8.dp
    above is Block.Item && below is Block.Item -> 6.dp
    else -> Space.s12
}

private fun headingStyle(level: Int): TextStyle = when (level) {
    1 -> AgentType.heading1
    2 -> AgentType.heading2
    else -> AgentType.heading3
}

@Composable
private fun Quote(content: @Composable () -> Unit) {
    val line = Nyx.colors.line
    Column(
        Modifier
            .drawBehind { drawRoundRect(line, size = Size(3.dp.toPx(), size.height), cornerRadius = CornerRadius(2.dp.toPx())) }
            .padding(start = Space.s16),
    ) { content() }
}

@Composable
internal fun Words(spans: List<Span>, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val plain = LocalPlainSymbols.current
    Text(remember(spans, colors, plain) { styled(spans, colors, plain) }, modifier, style = style, color = color)
}

private fun styled(spans: List<Span>, colors: NyxColors, plain: Boolean): AnnotatedString = buildAnnotatedString {
    for (span in spans) {
        var look = SpanStyle(
            fontWeight = if (span.bold) FontWeight.SemiBold else null,
            fontStyle = if (span.italic) FontStyle.Italic else null,
        )
        if (span.code) {
            look = look.merge(AgentType.inlineCode.toSpanStyle().copy(fontWeight = look.fontWeight))
                .copy(background = colors.sunken)
        }
        val link = span.link
        val text = if (plain) plainSymbols(span.text) else span.text
        if (link == null) {
            withStyle(look) { append(text) }
        } else {
            val shown = look.merge(SpanStyle(colors.onTint, textDecoration = TextDecoration.Underline))
            withLink(LinkAnnotation.Url(link, TextLinkStyles(shown))) { append(text) }
        }
    }
}
