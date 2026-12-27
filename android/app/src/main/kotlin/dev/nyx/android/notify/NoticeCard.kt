package dev.nyx.android.notify

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.words.elapsed
import dev.nyx.android.words.rememberWords

private val Shape = RoundedCornerShape(24.dp)

/** A notice inside the app, over whatever is open: an answer on its way, one that got lost, a Mac that is away. */
@Composable
fun NoticeCard(item: Posted, now: Long, modifier: Modifier = Modifier, onAction: (NoticeAction) -> Unit) {
    val colors = Nyx.colors
    val language = rememberWords()
    val words = item.notice.words(item.phase, NotificationChoices(), language)
    Column(
        modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .shadow(10.dp, Shape)
            .clip(Shape)
            .background(colors.card)
            .border(1.dp, colors.line, Shape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = 18.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(34.dp).background(colors.accent, CircleShape), contentAlignment = Alignment.Center) {
                Image(
                    painterResource(R.drawable.ic_notification),
                    contentDescription = null,
                    Modifier.size(20.dp),
                    colorFilter = ColorFilter.tint(colors.onAccent),
                )
            }
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                // Sending and failing have just happened. Only an absent Mac has a past.
                val ago = item.notice.since?.let { elapsed(it, now, language) }?.takeIf { item.phase == Phase.Offline }
                Text(
                    "NyX  ${item.notice.place}, ${if (ago == null) "now" else "$ago ago"}",
                    style = NyxType.destination.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Normal),
                    color = colors.muted,
                )
                Text(words.title, style = NyxType.button.copy(lineHeight = 21.sp))
                words.text?.let {
                    Text(it, style = NyxType.note.copy(fontSize = 15.sp, lineHeight = 21.sp), color = colors.muted)
                }
            }
        }
        if (item.phase is Phase.Sending) {
            LinearProgressIndicator(
                Modifier.fillMaxWidth().height(5.dp),
                color = colors.accent,
                trackColor = colors.sunken,
                strokeCap = StrokeCap.Round,
                gapSize = 0.dp,
            )
        }
        if (words.actions.isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                words.actions.forEachIndexed { index, action ->
                    CardButton(action.label, main = index == 0, Modifier.weight(1f)) { onAction(action) }
                }
            }
        }
    }
}

@Composable
private fun CardButton(label: String, main: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val colors = Nyx.colors
    Box(
        modifier
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(if (main) colors.tint else colors.sunken)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            style = NyxType.button.copy(fontSize = 15.sp),
            color = if (main) colors.onTint else colors.ink,
            textAlign = TextAlign.Center,
        )
    }
}
