package dev.nyx.android.look

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.Zoom
import dev.nyx.android.agent.pictures.enlarged
import dev.nyx.android.agent.pictures.enlarging
import dev.nyx.android.agent.pictures.fitted
import dev.nyx.android.design.Nyx

/** What a finger does to the page in the picture. Places and ways are parts of the picture. */
class PageTouch(val tap: (Offset) -> Unit, val scroll: (dx: Float, dy: Float) -> Unit)

/**
 * The picture, as large as it fits and at the top, to bring closer and to move. With [touch] it is a page: a tap is a click there,
 * and what a finger moves beyond the edge of the picture scrolls the page.
 */
@Composable
fun LivePicture(picture: ImageBitmap, name: String, touch: PageTouch?, modifier: Modifier = Modifier) {
    var held by remember { mutableStateOf(Zoom(atTop = true)) }
    var before by remember { mutableStateOf(Size.Unspecified) }
    val taps = remember { mutableStateListOf<Pair<Int, Offset>>() }
    var count by remember { mutableIntStateOf(0) }
    val down = stringResource(R.string.look_scroll_down)
    val up = stringResource(R.string.look_scroll_up)

    BoxWithConstraints(modifier.fillMaxSize().clipToBounds(), contentAlignment = Alignment.Center) {
        val view = Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        if (view.isEmpty()) return@BoxWithConstraints
        val whole = fitted(picture.width.toFloat() / picture.height, view)
        LaunchedEffect(view) {
            if (before.isSpecified) held = held.resized(before, view)
            before = view
        }
        // A picture of another shape stands somewhere else.
        val zoom = held.within(whole, view)
        Image(
            picture,
            null,
            Modifier
                .fillMaxSize()
                .semantics {
                    contentDescription = name
                    if (touch != null) {
                        customActions = listOf(
                            CustomAccessibilityAction(down) { touch.scroll(0f, STEP); true },
                            CustomAccessibilityAction(up) { touch.scroll(0f, -STEP); true },
                        )
                    }
                }
                .enlarging(
                    zoom, whole, view,
                    onZoom = { held = it },
                    onTap = touch?.let {
                        { at ->
                            zoom.placeOf(at, whole, view)?.let { place ->
                                taps += count++ to place
                                touch.tap(place)
                            }
                        }
                    },
                    onBeyond = touch?.let {
                        { left ->
                            // The page follows the finger, so it goes on when the finger goes up.
                            if (left != Offset.Zero) touch.scroll(-left.x / (whole.width * zoom.scale), -left.y / (whole.height * zoom.scale))
                        }
                    },
                )
                .enlarged { zoom },
            contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium,
        )
        for (tap in taps) key(tap.first) {
            Ripple({ zoom.viewOf(tap.second, whole, view) }) { taps -= tap }
        }
    }
}

/** A ring that spreads from where the page was tapped. */
@Composable
private fun Ripple(at: () -> Offset, onEnd: () -> Unit) {
    val spread = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        spread.animateTo(1f, tween(RIPPLE_MS))
        onEnd()
    }
    val color = Nyx.colors.accent
    Canvas(Modifier.fillMaxSize()) {
        val left = 1 - spread.value
        drawCircle(color, 7.dp.toPx() * left, at(), alpha = left)
        drawCircle(color, 6.dp.toPx() + 22.dp.toPx() * spread.value, at(), alpha = left, style = Stroke(3.dp.toPx()))
    }
}

private const val RIPPLE_MS = 550

/** How far a screen reader scrolls: nearly a page. */
private const val STEP = 0.8f
