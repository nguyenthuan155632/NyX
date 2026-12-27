package dev.nyx.android.attach

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.Upload

/** A picture or a file on its way into a terminal, over the keys. */
class PastingState(val picture: Attached, val problem: Problem?) {
    val failed: Boolean get() = problem != null || picture.state is Attached.State.Failed

    /** After the Mac may have pasted it, only the user can tell. */
    val again: Boolean get() = problem != null || picture.again
}

@Composable
fun PastingStrip(state: PastingState, onAgain: () -> Unit, onCancel: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .background(Nyx.colors.sunken)
        .padding(start = 10.dp, top = 8.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    if (state.picture.kind == Upload.Kind.Document) FileMark(state.picture, 48.dp) else AttachedThumb(state.picture, stringResource(R.string.attach_one), 48.dp)
    Text(
        when {
            state.problem?.why == NotTaken.Why.MayBeThere -> stringResource(R.string.attach_may_be_there, state.problem.message)
            state.problem != null -> state.problem.message
            state.picture.state is Attached.State.There -> stringResource(R.string.attach_pasting)
            else -> saidOf(state.picture)
        },
        Modifier.weight(1f).semantics { if (state.failed) liveRegion = LiveRegionMode.Polite },
        style = NyxType.small,
        color = if (state.failed) Nyx.colors.bad else Nyx.colors.ink,
        maxLines = 4,
    )
    if (state.failed && state.again) QuietButton(stringResource(R.string.try_again), onAgain)
    GlyphButton(Glyphs.CrossSmall, stringResource(if (state.failed) R.string.close else R.string.cancel), onCancel)
}
