package dev.nyx.android.agent.ask

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.AnswerWidth
import dev.nyx.android.design.Nyx

/** Where a panel is: below the conversation, or beside it on a phone that lies on its side. */
sealed interface DockShape {
    /** [bottom] is what the system bar covers. The panel takes no more than [most] of the height. */
    data class Below(val bottom: Dp, val most: Dp) : DockShape

    data class Beside(val bottom: Dp) : DockShape
}

/**
 * The raised card with the answers. When it is all too much for the screen, [content] scrolls and the [answers]
 * stay where they are.
 */
@Composable
fun Panel(
    shape: DockShape,
    gap: Dp = if (shape is DockShape.Beside) 12.dp else 14.dp,
    answers: @Composable ColumnScope.() -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = Nyx.colors
    when (shape) {
        is DockShape.Below -> {
            val round = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(round)
                    .background(colors.card)
                    .topLine(colors.line)
                    .aboveSystem(shape.bottom)
                    .padding(start = 20.dp, end = 20.dp, top = 21.dp, bottom = 6.dp),
                contentAlignment = Alignment.TopCenter,
            ) {
                Column(
                    Modifier.widthIn(max = AnswerWidth).heightIn(max = shape.most),
                    verticalArrangement = Arrangement.spacedBy(gap),
                ) {
                    Scrolling(gap, Modifier.weight(1f, fill = false), content)
                    answers()
                }
            }
        }
        is DockShape.Beside -> {
            val round = RoundedCornerShape(24.dp)
            Column(
                Modifier
                    .fillMaxHeight()
                    .padding(top = 14.dp, end = 14.dp, bottom = shape.bottom.coerceAtLeast(14.dp))
                    .clip(round)
                    .background(colors.card)
                    .border(1.dp, colors.line, round)
                    .padding(horizontal = 21.dp, vertical = 19.dp),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                Scrolling(gap, Modifier.weight(1f), content)
                answers()
            }
        }
    }
}

@Composable
private fun Scrolling(gap: Dp, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) = Column(
    modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
    verticalArrangement = Arrangement.spacedBy(gap),
    content = content,
)

/** Keeps clear of the system bar, or of the keyboard while it is up. */
@Composable
fun Modifier.aboveSystem(bottom: Dp): Modifier =
    windowInsetsPadding(WindowInsets.ime.union(WindowInsets(bottom = bottom)))

/** The hairline along the top edge and around its two corners. */
private fun Modifier.topLine(color: Color) = drawWithContent {
    drawContent()
    val line = 1.dp.toPx()
    drawRoundRect(
        color,
        Offset(-line / 2, line / 2),
        Size(size.width + line, size.height * 2),
        CornerRadius(28.dp.toPx()),
        Stroke(line),
    )
}
