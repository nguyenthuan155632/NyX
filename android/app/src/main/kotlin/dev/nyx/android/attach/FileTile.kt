package dev.nyx.android.attach

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.joined
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.words.fileGlyph
import dev.nyx.android.words.fileSize
import dev.nyx.android.words.rememberWords

private val TileShape = RoundedCornerShape(16.dp)

/** A file beside the pictures: what it is, its name with both ends, how large it is and how far. */
@Composable
internal fun FileTile(file: Attached, name: String) {
    val colors = Nyx.colors
    val failed = file.state is Attached.State.Failed
    val said = saidOf(file)
    val words = rememberWords()
    val size = file.size?.let { fileSize(it, words) }
    Row(
        Modifier
            .width(212.dp)
            .fillMaxHeight()
            .background(colors.sunken, TileShape)
            .border(1.dp, if (failed) colors.bad else colors.line, TileShape)
            .clearAndSetSemantics {
                contentDescription = name
                stateDescription = listOfNotNull(size, said).joinToString()
            }
            .padding(start = 12.dp, end = 32.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        FileMark(file, 32.dp)
        Column(Modifier.weight(1f)) {
            Text(name, style = NyxType.paneName.copy(fontSize = NyxType.small.fontSize), color = colors.ink, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            // What went wrong stands over the field, and is too long for here.
            val state = when (file.state) {
                Attached.State.Preparing -> stringResource(R.string.attach_preparing_file)
                is Attached.State.Sending -> joined(listOf(size, said), words)
                else -> size
            }
            state?.let { Text(it, style = NyxType.small, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }
}

/** Its icon, or how far it is while it is on its way. */
@Composable
internal fun FileMark(file: Attached, side: Dp) = Box(Modifier.size(side), contentAlignment = Alignment.Center) {
    val colors = Nyx.colors
    val icon = side * 0.72f
    when (val state = file.state) {
        Attached.State.Preparing -> Ring(null, icon, over = false)
        is Attached.State.Sending -> Ring(state.share, icon, over = false)
        Attached.State.Waiting -> GlyphIcon(Glyphs.Offline, icon, colors.muted)
        is Attached.State.Failed -> GlyphIcon(Glyphs.Risk, icon, colors.bad)
        is Attached.State.There -> GlyphIcon(fileGlyph(file.name), icon, colors.ink)
    }
}
