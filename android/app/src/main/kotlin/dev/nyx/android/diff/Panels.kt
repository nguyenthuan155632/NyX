package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import kotlinx.coroutines.delay

/** The ground of one row of a card that is made of rows of a lazy list. */
@Composable
fun Modifier.cardRow(first: Boolean, last: Boolean): Modifier {
    val colors = Nyx.colors
    return drawBehind {
        val radius = 20.dp.toPx()
        val line = 1.dp.toPx()
        // The card reaches out of the row where it goes on, and is cut there.
        val above = if (first) 0f else radius * 2
        val below = if (last) 0f else radius * 2
        val all = Size(size.width, size.height + above + below)
        clipRect {
            drawRoundRect(colors.card, Offset(0f, -above), all, CornerRadius(radius))
            drawRoundRect(
                colors.line,
                Offset(line / 2, line / 2 - above),
                Size(all.width - line, all.height - line),
                CornerRadius(radius - line / 2),
                Stroke(line),
            )
        }
    }
}

/** Cuts what lies in a [cardRow] to the card, inside its line: a row that is drawn aside does not stick out. */
fun Modifier.insideCard(first: Boolean, last: Boolean): Modifier {
    val top = if (first) 19.dp else 0.dp
    val bottom = if (last) 19.dp else 0.dp
    return padding(start = 1.dp, end = 1.dp, top = if (first) 1.dp else 0.dp, bottom = if (last) 1.dp else 0.dp)
        .clip(RoundedCornerShape(top, top, bottom, bottom))
}

/** Says [what] is under way to a screen reader instead of the bones. */
fun Modifier.bones(what: String): Modifier = clearAndSetSemantics { contentDescription = what }

/** Tells what came of something at the bottom of the page, and goes by itself. */
@Composable
fun PassingNote(text: String?, onGone: () -> Unit, modifier: Modifier = Modifier) {
    if (text == null) return
    LaunchedEffect(text) {
        delay(4_000)
        onGone()
    }
    Box(
        modifier
            .padding(16.dp)
            .widthIn(max = 480.dp)
            .heightIn(min = 48.dp)
            .background(Nyx.colors.ink, RoundedCornerShape(16.dp))
            .padding(horizontal = 16.dp, vertical = 12.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        contentAlignment = Alignment.CenterStart,
    ) { Text(text, style = NyxType.smallMedium, color = Nyx.colors.background) }
}
