package dev.nyx.android.diff

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** The top of a page about one file. [onBack] is null where the page stands beside its list. */
@Composable
fun FileBar(title: String, position: String?, onBack: (() -> Unit)?, below: @Composable () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 22.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) GlyphButton(Glyphs.Back, "Back", onBack) else Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f).padding(start = 4.dp, end = 8.dp)) {
            Text(
                title,
                Modifier.semantics { heading() },
                style = NyxType.cardTitle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            below()
        }
        if (position != null) Text(position, style = NyxType.smallMedium, color = Nyx.colors.muted)
    }
}

/** "+12 −4". */
@Composable
fun LineCounts(added: Int, removed: Int, modifier: Modifier = Modifier) {
    Row(modifier) {
        Text("+$added", style = DiffType.counts, color = Nyx.colors.good, maxLines = 1)
        Spacer(Modifier.width(6.dp))
        Text("−$removed", style = DiffType.counts, color = Nyx.colors.bad, maxLines = 1)
    }
}
