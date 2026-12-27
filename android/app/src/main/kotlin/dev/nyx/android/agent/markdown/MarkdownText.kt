package dev.nyx.android.agent.markdown

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.steps.CodeBlock
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxType

@Composable
fun MarkdownText(markdown: String, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val blocks = remember(markdown) { parseMarkdown(markdown) }
    Column(modifier) {
        blocks.forEachIndexed { index, block ->
            if (index > 0) Spacer(Modifier.height(if (block is Block.Item && blocks[index - 1] is Block.Item) 4.dp else 10.dp))
            when (block) {
                is Block.Paragraph -> Words(block.spans, NyxType.message, colors)
                is Block.Heading -> Words(
                    block.spans,
                    if (block.level <= 2) NyxType.cardTitle else NyxType.message.copy(fontWeight = FontWeight.SemiBold),
                    colors,
                    Modifier.semantics { heading() },
                )
                is Block.Item -> Row(Modifier.padding(start = 16.dp * block.depth.coerceAtMost(4))) {
                    Text(
                        block.marker,
                        Modifier.widthIn(min = 20.dp).padding(end = 6.dp),
                        style = NyxType.message,
                        color = colors.muted,
                        textAlign = TextAlign.Start,
                    )
                    Words(block.spans, NyxType.message, colors, Modifier.weight(1f))
                }
                is Block.Code -> CodeBlock(block.text)
            }
        }
    }
}

@Composable
private fun Words(spans: List<Span>, style: TextStyle, colors: NyxColors, modifier: Modifier = Modifier) =
    Text(remember(spans, colors) { styled(spans, colors) }, modifier, style = style)

private fun styled(spans: List<Span>, colors: NyxColors): AnnotatedString = buildAnnotatedString {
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
        if (link == null) {
            withStyle(look) { append(span.text) }
        } else {
            val shown = look.merge(SpanStyle(colors.onTint, textDecoration = TextDecoration.Underline))
            withLink(LinkAnnotation.Url(link, TextLinkStyles(shown))) { append(span.text) }
        }
    }
}
