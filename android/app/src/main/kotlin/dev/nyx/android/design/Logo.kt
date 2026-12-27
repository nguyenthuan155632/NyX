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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// The drawing of scripts/make-icon.swift in its own units: 1024 for the side of the tile. The mark keeps its colours in
// both themes.
private const val SIDE = 1024f
private const val RING = 300f
private const val GLOW = 410f
private val Umbra = Color(0xFF08080D)
private val Corona = Color(0xFFF9D9A6)
private val Ember = Color(0xFFF4B860)
private val Bone = Color(0xFFF7F3EC)
private val Rim = Color.White.copy(alpha = 0.07f)
private val Middle = Offset(SIDE / 2, SIDE / 2)
private val Chevron = PathParser().parsePathString("M392 432 L480 512 L392 592").toPath()

/** The ring of light: 40 wide, blurred by 26. Within the ring it is covered. */
private val Glow = Brush.radialGradient(
    290f / GLOW to Ember.copy(alpha = 0.392f),
    305f / GLOW to Ember.copy(alpha = 0.412f),
    320f / GLOW to Ember.copy(alpha = 0.329f),
    335f / GLOW to Ember.copy(alpha = 0.200f),
    350f / GLOW to Ember.copy(alpha = 0.090f),
    365f / GLOW to Ember.copy(alpha = 0.031f),
    380f / GLOW to Ember.copy(alpha = 0.008f),
    395f / GLOW to Ember.copy(alpha = 0.000f),
    410f / GLOW to Ember.copy(alpha = 0.000f),
    center = Middle,
    radius = GLOW,
)

/** Below this the ring would be a hair: the drawing fills more of the tile, and the ring is stronger. */
private val Small = 40.dp

/** The mark in its dark tile, on any ground. Decoration: the name NyX always stands beside or below it. */
@Composable
fun Logo(size: Dp, modifier: Modifier = Modifier) = Canvas(modifier.size(size)) {
    scale(this.size.width / SIDE, pivot = Offset.Zero) {
        drawRoundRect(Umbra, size = Size(SIDE, SIDE), cornerRadius = CornerRadius(230f))
        if (size < Small) scale(1.25f, pivot = Middle) { mark(ring = 30f) } else mark(ring = 18f)
        drawRoundRect(Rim, Offset(6f, 6f), Size(SIDE - 12f, SIDE - 12f), CornerRadius(224f), Stroke(12f))
    }
}

private fun DrawScope.mark(ring: Float) {
    drawCircle(Glow, GLOW, Middle)
    drawCircle(Umbra, RING, Middle)
    drawCircle(Corona, RING, Middle, style = Stroke(ring))
    drawPath(Chevron, Bone, style = Stroke(52f, cap = StrokeCap.Round, join = StrokeJoin.Round))
    drawRoundRect(Ember, Offset(526f, 560f), Size(128f, 44f), CornerRadius(22f))
}

/** The mark and the name, large. The home screen sets the two itself, in the size of its header. */
@Composable
fun Wordmark(modifier: Modifier = Modifier) =
    Row(modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Logo(34.dp)
        Text("NyX", style = NyxType.wordmarkLarge)
    }
