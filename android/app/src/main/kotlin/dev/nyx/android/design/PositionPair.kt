package dev.nyx.android.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** What one agent holds. [more] are lines under it: what would change its mind, what it costs if it is wrong. */
class Position(val who: String, val text: String, val color: Color, val more: List<String> = emptyList(), val action: (@Composable () -> Unit)? = null)

/** What both hold: side by side where there is room for it, and under each other on a phone. */
@Composable
fun PositionPair(positions: List<Position>, modifier: Modifier = Modifier) = BoxWithConstraints(modifier.fillMaxWidth()) {
    if (maxWidth >= 560.dp) {
        Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(12.dp)) { positions.forEach { PositionCard(it, Modifier.weight(1f).fillMaxHeight()) } }
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) { positions.forEach { PositionCard(it, Modifier.fillMaxWidth()) } }
    }
}

@Composable
private fun PositionCard(position: Position, modifier: Modifier) = NyxCard(modifier, spacing = 8.dp) {
    Column(Modifier.seatBar(position.color), Arrangement.spacedBy(6.dp)) {
        Text(position.who, Modifier.semantics { heading() }, style = NyxType.label, color = position.color)
        Text(position.text, style = NyxType.message)
        position.more.forEach { Text(it, style = NyxType.small, color = Nyx.colors.muted) }
    }
    position.action?.invoke()
}

/** A bar at the left in the colour of who says it. */
fun Modifier.seatBar(color: Color): Modifier = drawBehind {
    drawRoundRect(color, size = Size(3.dp.toPx(), size.height), cornerRadius = CornerRadius(1.5.dp.toPx()))
}.padding(start = 13.dp)
