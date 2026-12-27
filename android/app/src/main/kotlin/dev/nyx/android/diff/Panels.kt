package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import kotlinx.coroutines.delay

/** A line across the page about its state, with something to do about it. */
@Composable
fun Banner(
    glyph: Glyph,
    text: String,
    ground: Color,
    color: Color,
    modifier: Modifier = Modifier,
    action: String? = null,
    onAction: () -> Unit = {},
) {
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, bottom = 12.dp)
            .background(ground, RoundedCornerShape(16.dp))
            .padding(start = 14.dp, end = 6.dp, top = 6.dp, bottom = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(glyph, 21.dp, color)
        Text(text, Modifier.weight(1f).padding(vertical = 4.dp), style = DiffType.banner)
        if (action != null) QuietButton(action, onAction, Modifier.padding(horizontal = 6.dp), color = color)
    }
}

/** The page when there is no list: a picture, a sentence, and what can be done. */
@Composable
fun MiddleMessage(
    glyph: Glyph,
    ground: Color,
    color: Color,
    title: String,
    text: String,
    modifier: Modifier = Modifier,
    buttons: (@Composable ColumnScope.() -> Unit)? = null,
) {
    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            Modifier
                .widthIn(max = 480.dp)
                .verticalScroll(rememberScrollState())
                .padding(start = 32.dp, end = 32.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier.padding(bottom = 6.dp).size(76.dp).background(ground, RoundedCornerShape(28.dp)),
                contentAlignment = Alignment.Center,
            ) { GlyphIcon(glyph, 34.dp, color) }
            Text(title, Modifier.semantics { heading() }, style = DiffType.sheetTitle, textAlign = TextAlign.Center)
            Text(text, style = DiffType.explanation, color = Nyx.colors.muted, textAlign = TextAlign.Center)
            if (buttons != null) {
                Column(
                    Modifier.fillMaxWidth().padding(top = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    content = buttons,
                )
            }
        }
    }
}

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

/** The place of a word that is not there yet. */
@Composable
fun Bone(width: Dp, height: Dp, modifier: Modifier = Modifier, radius: Dp = 7.dp) {
    Box(modifier.size(width, height).background(Nyx.colors.sunken, RoundedCornerShape(radius)))
}

/** As [Bone], with a share of the width. */
@Composable
fun Bone(share: Float, height: Dp, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth(share).height(height).background(Nyx.colors.sunken, RoundedCornerShape(7.dp)))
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
