package dev.nyx.android.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

private val Crescent = PathParser()
    .parsePathString("M19.5 3.5 A12.8 12.8 0 1 0 28.5 20 A10.5 10.5 0 0 1 19.5 3.5 z")
    .toPath()

/** Decoration: the name NyX always stands beside or below it. */
@Composable
fun Logo(size: Dp, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Canvas(modifier.size(size)) {
        scale(this.size.width / 32f, pivot = Offset.Zero) {
            drawPath(Crescent, colors.ink)
            drawRoundRect(colors.accent, Offset(20.5f, 9f), Size(4.6f, 9.5f), CornerRadius(1.4f))
        }
    }
}

/** The mark and the name, large. The home screen sets the two itself, in the size of its header. */
@Composable
fun Wordmark(modifier: Modifier = Modifier) =
    Row(modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Logo(34.dp)
        Text("NyX", style = NyxType.wordmarkLarge)
    }
