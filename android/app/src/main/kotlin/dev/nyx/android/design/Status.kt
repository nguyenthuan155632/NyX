package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The state of a pane. Each has a shape of its own, so colour is never the only sign. */
enum class Status(val glyph: Glyph) {
    Idle(Glyphs.Idle),
    Running(Glyphs.Running),
    Working(Glyphs.Working),
    Waiting(Glyphs.Waiting),
    Finished(Glyphs.Finished),
    Failed(Glyphs.Failed);

    val color: Color
        @Composable @ReadOnlyComposable get() = Nyx.colors.let {
            when (this) {
                Idle -> it.muted
                Running -> it.running
                Working -> it.busy
                Waiting -> it.accent
                Finished -> it.good
                Failed -> it.bad
            }
        }
}

/** The state as an icon. Words beside it say the same, so it is decoration. */
@Composable
fun StatusIcon(status: Status, size: Dp, modifier: Modifier = Modifier) =
    GlyphIcon(status.glyph, size, status.color, modifier, onTop = Nyx.colors.onAccent)

/** The state as a chip with words. Only "waiting" is filled. */
@Composable
fun StatusChip(status: Status, text: String, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val waiting = status == Status.Waiting
    val fill = when (status) {
        Status.Idle -> colors.sunken
        Status.Running -> colors.runningSoft
        Status.Working -> colors.workingSoft
        Status.Waiting -> colors.accent
        Status.Finished -> colors.finishedSoft
        Status.Failed -> colors.problemSoft
    }
    val content = if (waiting) colors.onAccent else status.color
    Row(
        modifier.background(fill, CircleShape).heightIn(min = 28.dp).padding(start = 8.dp, end = 11.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(if (waiting) Glyphs.Question else status.glyph, 15.dp, content)
        Text(text, style = NyxType.chip, color = content, maxLines = 1)
    }
}
