package dev.nyx.android.changes.discard

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import kotlinx.coroutines.delay

/** Stays over the files for as long as what was discarded last can be brought back from here. */
@Composable
internal fun UndoRow(last: LastDiscard, enabled: Boolean, onUndo: () -> Unit, modifier: Modifier = Modifier) = Row(
    modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 4.dp, end = 8.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterVertically,
) {
    Text(
        pluralStringResource(R.plurals.discard_done, last.done.discarded, last.done.discarded),
        Modifier.weight(1f),
        style = NyxType.small,
        color = Nyx.colors.muted,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
    QuietButton(stringResource(R.string.discard_undo_last), onUndo, enabled = enabled)
}

/** In its place while the Mac is at it, which takes a while with many files. */
@Composable
internal fun WorkRow(work: Discarding.Work, modifier: Modifier = Modifier) = Row(
    modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 4.dp, end = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(
        stringResource(if (work == Discarding.Work.Undo) R.string.discard_undoing else R.string.discard_doing),
        style = NyxType.small,
        color = Nyx.colors.muted,
    )
}

/** Says at the bottom of the page that it is done, long enough to change one's mind. */
@Composable
internal fun DiscardedNote(last: LastDiscard, enabled: Boolean, onUndo: () -> Unit, onGone: () -> Unit, modifier: Modifier = Modifier) {
    LaunchedEffect(last) {
        delay(NOTE_MS)
        onGone()
    }
    val colors = Nyx.colors
    Row(
        modifier
            .padding(16.dp)
            .widthIn(max = 480.dp)
            .heightIn(min = 52.dp)
            .background(colors.ink, RoundedCornerShape(16.dp))
            .padding(start = 16.dp, end = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Text(
            pluralStringResource(R.plurals.discard_done, last.done.discarded, last.done.discarded),
            Modifier.weight(1f, fill = false),
            style = NyxType.smallMedium,
            color = colors.background,
        )
        NyxButton(stringResource(R.string.discard_undo), onUndo, look = ButtonLook.Tinted, size = ButtonSize.Small, enabled = enabled)
    }
}

internal const val NOTE_MS = 10_000L
