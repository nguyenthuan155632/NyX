package dev.nyx.android.agent.pictures

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.PictureColors
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.described
import dev.nyx.android.link.Loaded
import kotlin.math.max
import kotlin.math.roundToInt

/** All pictures of the conversation with the screen for themselves, beginning with [first]. */
@Composable
fun PictureViewer(shots: List<Shot>, first: Shot, pictures: Pictures, online: Boolean, onClose: () -> Unit) = Dialog(
    onDismissRequest = onClose,
    properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
) {
    val pager = rememberPagerState(shots.indexOfFirst { it.key == first.key }.coerceAtLeast(0)) { shots.size }
    var enlarged by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(PictureColors.ground).safeDrawingPadding()) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = Space.s4),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RoundButton(Glyphs.No, stringResource(R.string.close), onClose, color = PictureColors.ink)
            Column(Modifier.weight(1f).padding(horizontal = Space.s4)) {
                shots.getOrNull(pager.currentPage)?.let {
                    Text(
                        pictureName(it),
                        Modifier.semantics { heading() },
                        style = NyxType.rowTitle,
                        color = PictureColors.ink,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (shots.size > 1) {
                    Text(
                        stringResource(R.string.agent_picture_place, pager.currentPage + 1, shots.size),
                        style = NyxType.small,
                        color = PictureColors.muted,
                    )
                }
            }
        }
        HorizontalPager(pager, Modifier.weight(1f), userScrollEnabled = !enlarged, key = { shots.getOrNull(it)?.key ?: it }) { page ->
            val shot = shots.getOrNull(page) ?: return@HorizontalPager
            val here = pager.currentPage == page
            Enlargeable(shot, pictures, online, here) { if (here) enlarged = it }
        }
    }
}

/** One picture: two fingers or a double tap bring it closer, and then one finger moves it. */
@Composable
private fun Enlargeable(shot: Shot, pictures: Pictures, online: Boolean, here: Boolean, onEnlarged: (Boolean) -> Unit) {
    var zoom by remember(shot) { mutableStateOf(Zoom()) }
    val tell by rememberUpdatedState(onEnlarged)
    LaunchedEffect(here) { if (!here) zoom = Zoom() }
    LaunchedEffect(zoom.isOn, here) { tell(zoom.isOn) }

    BoxWithConstraints(Modifier.fillMaxSize().clipToBounds(), contentAlignment = Alignment.Center) {
        val view = Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        val reading = rememberPicture(shot, (max(view.width, view.height) * 1.5f).roundToInt(), pictures, online)
        when (val now = reading.now) {
            is Loaded.Ready -> {
                val picture = fitted(now.value.width.toFloat() / now.value.height, view)
                val middle = Offset(view.width / 2, view.height / 2)
                val fingers = rememberTransformableState { at, factor, pan, _ ->
                    zoom = zoom.by(factor, (if (at == Offset.Unspecified) middle else at) - middle, pan, picture, view)
                }
                Image(
                    now.value,
                    pictureName(shot),
                    Modifier
                        .fillMaxSize()
                        .pointerInput(picture, view) {
                            detectTapGestures(onDoubleTap = { zoom = zoom.toggled(it - middle, picture, view) })
                        }
                        // At its own size a finger turns to the next picture instead.
                        .transformable(fingers, canPan = { zoom.isOn })
                        .graphicsLayer {
                            scaleX = zoom.scale
                            scaleY = zoom.scale
                            translationX = zoom.moved.x
                            translationY = zoom.moved.y
                        },
                    contentScale = ContentScale.Fit,
                )
            }
            is Loaded.Failed -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    now.message.ifBlank { stringResource(R.string.agent_picture_failed) },
                    Modifier.padding(horizontal = Space.s32),
                    style = NyxType.stateText,
                    color = PictureColors.muted,
                )
                QuietButton(stringResource(R.string.retry), reading.again, color = PictureColors.accent)
            }
            Loaded.Loading -> Canvas(
                Modifier.fillMaxSize().padding(Space.s16).described(stringResource(R.string.agent_picture_reading)),
            ) {
                val size = fitted(shot.aspect, size)
                drawRect(PictureColors.frame, Offset((this.size.width - size.width) / 2, (this.size.height - size.height) / 2), size)
            }
        }
    }
}
