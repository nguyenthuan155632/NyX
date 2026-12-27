package dev.nyx.android.attach

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.PictureColors
import dev.nyx.android.design.Space
import dev.nyx.android.link.Upload

private val Side = 72.dp
private val ThumbShape = RoundedCornerShape(16.dp)

/** The pictures and files that go with the text, each with how far it is and a way to take it out again. */
@Composable
fun AttachedRow(pictures: List<Attached>, canRemove: Boolean, onRemove: (Long) -> Unit, modifier: Modifier = Modifier) = Row(
    modifier.horizontalScroll(rememberScrollState()),
    Arrangement.spacedBy(Space.s8),
) {
    pictures.forEachIndexed { index, picture ->
        val isFile = picture.kind == Upload.Kind.Document
        val name = picture.name?.takeIf { isFile } ?: stringResource(if (isFile) R.string.attach_file_of else R.string.attach_picture, index + 1, pictures.size)
        Box(if (isFile) Modifier.height(Side) else Modifier.size(Side)) {
            if (isFile) FileTile(picture, name) else AttachedThumb(picture, name, Side)
            if (canRemove) RemoveButton(stringResource(R.string.attach_remove, name), Modifier.align(Alignment.TopEnd)) { onRemove(picture.id) }
        }
    }
}

/** A picture, [side] wide and high. */
@Composable
fun AttachedThumb(picture: Attached, name: String, side: Dp) {
    val colors = Nyx.colors
    val said = saidOf(picture)
    val there = picture.state is Attached.State.There
    Box(
        Modifier
            .size(side)
            .clip(ThumbShape)
            .background(colors.sunken)
            .border(1.dp, if (picture.state is Attached.State.Failed) colors.bad else colors.line, ThumbShape)
            .semantics {
                contentDescription = name
                stateDescription = said
            },
        contentAlignment = Alignment.Center,
    ) {
        if (picture.thumb != null) Image(picture.thumb, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        if (!there && picture.thumb != null) Box(Modifier.fillMaxSize().background(PictureColors.ground.copy(alpha = 0.5f)))
        val ink = if (picture.thumb != null) PictureColors.ink else colors.muted
        when (val state = picture.state) {
            Attached.State.Preparing -> Ring(null, side * 0.42f, over = picture.thumb != null)
            is Attached.State.Sending -> Ring(state.share, side * 0.42f, over = picture.thumb != null)
            Attached.State.Waiting -> GlyphIcon(Glyphs.Offline, 24.dp, ink)
            is Attached.State.Failed -> GlyphIcon(Glyphs.Risk, 24.dp, ink)
            is Attached.State.There -> Unit
        }
    }
}

/** The state in words, for a screen reader and for a line beside the picture. */
@Composable
internal fun saidOf(of: Attached): String = when (val state = of.state) {
    Attached.State.Preparing -> stringResource(if (of.kind == Upload.Kind.Document) R.string.attach_preparing_file else R.string.attach_preparing)
    Attached.State.Waiting -> stringResource(R.string.attach_waiting)
    is Attached.State.Sending -> stringResource(R.string.attach_sending, (state.share * 100).toInt())
    is Attached.State.There -> stringResource(R.string.attach_there)
    is Attached.State.Failed -> state.message
}

/** How much is there. Without a [share] it only turns. [over] a picture it has the colours for that. */
@Composable
internal fun Ring(share: Float?, size: Dp, over: Boolean) {
    val filled by animateFloatAsState(share ?: 0.25f, tween(250), label = "share")
    val turn = if (share == null) {
        rememberInfiniteTransition(label = "turn").animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), label = "turn").value
    } else {
        0f
    }
    val colors = Nyx.colors
    Canvas(Modifier.size(size)) {
        val line = 3.dp.toPx()
        val inside = Size(this.size.width - line, this.size.height - line)
        val corner = Offset(line / 2, line / 2)
        drawArc(if (over) PictureColors.ink.copy(alpha = 0.35f) else colors.line, 0f, 360f, false, corner, inside, style = Stroke(line))
        drawArc(
            if (over) PictureColors.accent else colors.accent,
            turn - 90f,
            360f * filled.coerceAtLeast(0.03f),
            false,
            corner,
            inside,
            style = Stroke(line, cap = StrokeCap.Round),
        )
    }
}

/** Small to look at, and as large as a finger needs. */
@Composable
private fun RemoveButton(description: String, modifier: Modifier, onClick: () -> Unit) = Box(
    modifier
        .size(Space.touch)
        .clip(CircleShape)
        .clickable(role = Role.Button, onClick = onClick)
        .semantics { contentDescription = description }
        .padding(5.dp),
    contentAlignment = Alignment.TopEnd,
) {
    Box(Modifier.size(22.dp).background(PictureColors.ground.copy(alpha = 0.8f), CircleShape), contentAlignment = Alignment.Center) {
        GlyphIcon(Glyphs.CrossSmall, 14.dp, PictureColors.ink)
    }
}
