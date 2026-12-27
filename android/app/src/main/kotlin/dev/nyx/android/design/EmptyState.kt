package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * A screen that has nothing to show, and why: empty, failed, or not possible now. It stands in the middle of the
 * room it gets and scrolls when that is too low. [bottom] is what the system bar takes of that room.
 */
@Composable
fun EmptyState(
    glyph: Glyph,
    title: String,
    text: String,
    modifier: Modifier = Modifier,
    tone: Tone = Tone.Accent,
    bottom: Dp = 0.dp,
    actions: (@Composable ColumnScope.() -> Unit)? = null,
) {
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .heightIn(min = maxHeight)
                .widthIn(max = 480.dp)
                .fillMaxWidth()
                .padding(start = 32.dp, end = 32.dp, bottom = 24.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier
                    .padding(bottom = 6.dp)
                    .size(76.dp)
                    .background(tone.fill, RoundedCornerShape(28.dp)),
                contentAlignment = Alignment.Center,
            ) { GlyphIcon(glyph, 34.dp, tone.content) }
            Text(
                title,
                Modifier.semantics { heading() },
                style = NyxType.stateTitle,
                textAlign = TextAlign.Center,
            )
            Text(text, style = NyxType.stateText, color = Nyx.colors.muted, textAlign = TextAlign.Center)
            if (actions != null) {
                Column(
                    Modifier.fillMaxWidth().padding(top = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    content = actions,
                )
            }
        }
    }
}

/** Holds the place of a text or a picture that is still on its way. Decoration: say in words what is awaited. */
@Composable
fun SkeletonBar(height: Dp, modifier: Modifier = Modifier, corner: Dp = 7.dp) =
    Box(modifier.height(height).background(Nyx.colors.sunken, RoundedCornerShape(corner)))
