package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** Where a [Banner] stands: under the bar of a page, over what the page shows. */
val UnderBar = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp)

/** A line over the content that says what is not as usual, and what can be done about it. */
@Composable
fun Banner(
    text: String,
    glyph: Glyph,
    tone: Tone,
    modifier: Modifier = Modifier,
    action: String? = null,
    onAction: () -> Unit = {},
) {
    Row(
        modifier
            .fillMaxWidth()
            .background(tone.fill, FieldShape)
            .heightIn(min = 41.dp)
            .padding(start = 14.dp, end = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(glyph, 21.dp, tone.content)
        Text(text, Modifier.weight(1f).padding(vertical = 10.dp), style = NyxType.banner)
        if (action != null) {
            Box(
                Modifier
                    .padding(vertical = 6.dp)
                    .heightIn(min = 48.dp)
                    .clip(KeyShape)
                    .clickable(role = Role.Button, onClick = onAction)
                    .padding(horizontal = 10.dp),
                contentAlignment = Alignment.Center,
            ) { Text(action, style = NyxType.bannerAction, color = tone.content) }
        }
    }
}
