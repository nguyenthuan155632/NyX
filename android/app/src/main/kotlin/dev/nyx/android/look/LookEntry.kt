package dev.nyx.android.look

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.NoPictures
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.rememberPicture
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.RowDivider
import dev.nyx.android.findings.ago
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.words.rememberWords

/** What leads from the home screen to the pictures of the Mac. */
class LookEntry(
    val open: () -> Unit,
    val openNotes: () -> Unit,
    /** What the Mac sent last. */
    val newest: PhoneNote? = null,
    val pictures: Pictures = NoPictures,
)

/** One card among those of the home screen. */
fun LazyListScope.lookCard(entry: LookEntry?, now: Long, online: Boolean, modifier: Modifier = Modifier) {
    if (entry != null) item(key = "look") { LookCard(entry, now, online, modifier) }
}

@Composable
private fun LookCard(entry: LookEntry, now: Long, online: Boolean, modifier: Modifier) = ListCard(modifier) {
    ListRow(stringResource(R.string.look_at_mac), note = stringResource(R.string.look_at_mac_note), glyph = Glyphs.Read, onClick = entry.open)
    val note = entry.newest ?: return@ListCard
    RowDivider(afterGlyph = true)
    ListRow(
        note.title,
        note = stringResource(R.string.notes_newest, ago(note.at, now, rememberWords())),
        glyph = Glyphs.Picture,
        onClick = entry.openNotes,
        trailing = { if (note.picture != null) Thumbnail(note, entry.pictures, online) else GlyphIcon(Glyphs.Forward, 17.dp, Nyx.colors.muted) },
    )
}

@Composable
private fun Thumbnail(note: PhoneNote, pictures: Pictures, online: Boolean) {
    val shot = note.shot ?: return
    val side = with(LocalDensity.current) { 120.dp.roundToPx() }
    val reading = rememberPicture(shot, side, pictures, online)
    Box(Modifier.size(56.dp, 44.dp).clip(KeyShape).background(Nyx.colors.sunken), contentAlignment = Alignment.Center) {
        when (val now = reading.now) {
            is Loaded.Ready -> Image(now.value, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alignment = Alignment.TopCenter)
            else -> GlyphIcon(Glyphs.Picture, 18.dp, Nyx.colors.muted.copy(alpha = 0.5f))
        }
    }
}
