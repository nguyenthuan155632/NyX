package dev.nyx.android.home

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.words.WaitingPane
import dev.nyx.android.words.elapsed

/** What an agent asks, with the two ways to deal with it. [online] is false while the link is down. */
@Composable
fun WaitingCard(
    waiting: WaitingPane,
    now: Long,
    online: Boolean,
    onAnswer: () -> Unit,
    onSeeTerminal: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = Nyx.colors
    CompositionLocalProvider(LocalContentColor provides colors.onAccent) {
        Column(
            modifier
                .fillMaxWidth()
                .background(colors.accent, RoundedCornerShape(24.dp))
                .padding(start = 20.dp, end = 20.dp, top = 18.dp, bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GlyphIcon(Glyphs.Question, 19.dp, colors.onAccent)
                Text(waiting.title, Modifier.weight(1f), style = NyxType.label)
                Text(
                    waiting.pane.since?.let { elapsed(it, now) } ?: "just now",
                    style = NyxType.smallMedium,
                )
            }
            Text(waiting.question, Modifier.semantics { heading() }, style = NyxType.question)
            Row(
                // With a large font one text may need two lines: both buttons grow with it.
                Modifier.widthIn(max = 480.dp).height(IntrinsicSize.Min),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                NyxButton("Answer", onAnswer, Modifier.weight(1f).fillMaxHeight(), ButtonLook.OnAccent, enabled = online)
                NyxButton("See terminal", onSeeTerminal, Modifier.weight(1f).fillMaxHeight(), ButtonLook.OnAccentOutlined)
            }
        }
    }
}
