package dev.nyx.android.agent.pictures

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.PictureColors
import dev.nyx.android.design.Space
import dev.nyx.android.design.described
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureRef.Source

private const val MOST_SHOWN = 3
private val Cell = 104.dp

/** The most a picture that stands alone takes. */
private val AloneWidth = 260.dp
private val AloneHeight = 220.dp

/** Up to three pictures beside each other. The last one says how many more there are. */
@Composable
fun PictureRow(shots: List<Shot>, pictures: Pictures, online: Boolean, onOpen: (Shot) -> Unit, modifier: Modifier = Modifier) {
    if (shots.size == 1) {
        val shot = shots.single()
        val aspect = shot.aspect.coerceIn(0.5f, 2.6f)
        Thumb(shot, pictures, online, more = 0, { onOpen(shot) }, modifier.width(minOf(AloneWidth, AloneHeight * aspect)).aspectRatio(aspect))
        return
    }
    Row(modifier, Arrangement.spacedBy(Space.s8)) {
        shots.take(MOST_SHOWN).forEachIndexed { index, shot ->
            val more = if (index == MOST_SHOWN - 1) shots.size - MOST_SHOWN else 0
            Thumb(shot, pictures, online, more, { onOpen(shot) }, Modifier.weight(1f, fill = false).size(Cell))
        }
    }
}

@Composable
private fun Thumb(shot: Shot, pictures: Pictures, online: Boolean, more: Int, onOpen: () -> Unit, modifier: Modifier) {
    val colors = Nyx.colors
    val side = with(LocalDensity.current) { AloneWidth.roundToPx() }
    val reading = rememberPicture(shot, side, pictures, online)
    val now = reading.now
    val gone = now is Loaded.Failed && now.gone
    val failed = now is Loaded.Failed && !now.gone
    val name = pictureName(shot)
    val said = when {
        failed -> stringResource(R.string.agent_picture_retry, name)
        gone -> stringResource(R.string.agent_picture_gone_named, name)
        more > 0 -> pluralStringResource(R.plurals.agent_picture_more, more, name, more)
        else -> name
    }
    Box(
        modifier
            .clip(FieldShape)
            .background(colors.sunken)
            .border(1.dp, colors.line, FieldShape)
            .clickable(role = Role.Button, onClick = if (failed) reading.again else onOpen)
            .described(said),
        contentAlignment = Alignment.Center,
    ) {
        when (now) {
            is Loaded.Ready -> Image(now.value, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alignment = Alignment.TopCenter)
            is Loaded.Failed -> if (gone) {
                Text(
                    stringResource(R.string.agent_picture_gone),
                    Modifier.padding(Space.s8),
                    style = NyxType.small,
                    color = colors.muted,
                    textAlign = TextAlign.Center,
                )
            } else {
                GlyphIcon(Glyphs.Refresh, 22.dp, colors.muted)
            }
            Loaded.Loading -> GlyphIcon(Glyphs.Picture, 22.dp, colors.muted.copy(alpha = 0.5f))
        }
        if (more > 0) {
            Box(Modifier.fillMaxSize().background(colors.scrim), contentAlignment = Alignment.Center) {
                Text("+$more", style = NyxType.cardTitle, color = PictureColors.ink)
            }
        }
    }
}

class PictureReading(val now: Loaded<ImageBitmap>, val again: () -> Unit)

/** Reads [shot] once it is in view, and once more when the Mac is back. */
@Composable
fun rememberPicture(shot: Shot, side: Int, pictures: Pictures, online: Boolean): PictureReading {
    var now by remember(shot, pictures) {
        mutableStateOf<Loaded<ImageBitmap>>(pictures.kept(shot)?.let { Loaded.Ready(it) } ?: Loaded.Loading)
    }
    var tries by remember(shot) { mutableIntStateOf(0) }
    LaunchedEffect(shot, side, pictures, online, tries) {
        val read = pictures.load(shot, side)
        // A smaller one that is at hand is better than none.
        if (read is Loaded.Ready || now !is Loaded.Ready) now = read
    }
    return PictureReading(now) {
        now = Loaded.Loading
        tries++
    }
}

/** What a screen reader says of it, and what stands over it in the viewer. */
@Composable
fun pictureName(shot: Shot): String = shot.ref.title ?: stringResource(
    when (shot.ref.source) {
        Source.Prompt -> R.string.agent_picture_prompt
        Source.Read -> R.string.agent_picture_read
        Source.Tool -> R.string.agent_picture_tool
        Source.Screenshot -> R.string.agent_picture_screenshot
    },
)
