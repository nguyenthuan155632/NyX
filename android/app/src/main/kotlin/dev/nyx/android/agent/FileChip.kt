package dev.nyx.android.agent

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Space
import dev.nyx.android.link.SentFile
import dev.nyx.android.words.fileGlyph
import dev.nyx.android.words.fileSize
import dev.nyx.android.words.rememberWords

private val ChipShape = RoundedCornerShape(16.dp)

/** A file that went with what the person said. It stays on the Mac, which a tap says. */
@Composable
internal fun FileChip(file: SentFile) {
    val colors = Nyx.colors
    val context = LocalContext.current
    Row(
        Modifier
            .heightIn(min = Space.touch)
            .clip(ChipShape)
            .background(colors.card)
            .border(1.dp, colors.line, ChipShape)
            .clickable { Toast.makeText(context, R.string.agent_file_on_mac, Toast.LENGTH_LONG).show() }
            .padding(horizontal = Space.s12, vertical = Space.s8),
        horizontalArrangement = Arrangement.spacedBy(Space.s8),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(fileGlyph(file.name), 20.dp, colors.muted)
        Text(file.name, Modifier.weight(1f, fill = false), style = NyxType.small, color = colors.ink, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
        file.size?.let { Text(fileSize(it, rememberWords()), style = NyxType.small, color = colors.muted, maxLines = 1) }
    }
}
