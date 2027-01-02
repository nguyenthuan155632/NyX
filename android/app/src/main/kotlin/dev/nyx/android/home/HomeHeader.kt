package dev.nyx.android.home

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.debug.debugMenuGesture
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** The name of the app, and the Mac it is connected to. */
@Composable
fun HomeHeader(macName: String, online: Boolean, onMac: () -> Unit, connecting: Boolean = false, onUsage: (() -> Unit)? = null) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Logo(26.dp, Modifier.debugMenuGesture())
        Text(stringResource(R.string.app_name), style = NyxType.wordmark)
        Row(Modifier.weight(1f), Arrangement.End, Alignment.CenterVertically) {
            UsageButton(onUsage)
            MacStatus(macName, online, onMac, Modifier.weight(1f, fill = onUsage == null), Alignment.End, connecting)
        }
    }
}

/** Beside the Mac, in every arrangement. It is not there for a Mac that does not tell how much is used. */
@Composable
fun UsageButton(onUsage: (() -> Unit)?) {
    if (onUsage != null) GlyphButton(Glyphs.Gauge, stringResource(R.string.usage_open), onUsage)
}

/** The Mac and whether it can be reached. A tap leads to the settings. */
@Composable
fun MacStatus(
    macName: String,
    online: Boolean,
    onMac: () -> Unit,
    modifier: Modifier = Modifier,
    side: Alignment.Horizontal = Alignment.Start,
    connecting: Boolean = false,
) {
    val colors = Nyx.colors
    val description = stringResource(
        when {
            online -> R.string.home_mac_connected
            connecting -> R.string.home_mac_connecting
            else -> R.string.home_mac_offline
        },
        macName,
    )
    val bad = !online && !connecting
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clip(KeyShape)
            .clickable(onClick = onMac)
            .semantics(mergeDescendants = true) { contentDescription = description },
        horizontalArrangement = Arrangement.spacedBy(7.dp, side),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // A ring instead of a dot: colour is never the only sign.
        val dot = if (online) Modifier.background(colors.good, CircleShape) else Modifier.border(2.dp, if (bad) colors.bad else colors.muted, CircleShape)
        Box(dot.size(8.dp))
        Text(
            if (bad) stringResource(R.string.home_offline) else macName,
            style = NyxType.smallMedium,
            color = if (bad) colors.bad else colors.muted,
            textAlign = TextAlign.End,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
