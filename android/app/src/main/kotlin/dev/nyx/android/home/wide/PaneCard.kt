package dev.nyx.android.home.wide

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.StatusChip
import dev.nyx.android.home.StateIcon
import dev.nyx.android.home.status
import dev.nyx.android.link.Pane
import dev.nyx.android.words.paneStatus
import dev.nyx.android.words.rememberWords

/** The time the state cards count from, in Unix seconds. */
internal val LocalNow = compositionLocalOf { 0L }

/** One pane in its place: its state and name, and under them [content]. The [active] one has the keys. */
@Composable
internal fun PaneCard(pane: Pane, active: Boolean, onChoose: () -> Unit, content: @Composable () -> Unit) {
    val colors = Nyx.colors
    val edge = if (active) 2.dp else 1.dp
    Column(
        Modifier
            .fillMaxSize()
            .clip(FieldShape)
            .background(colors.card)
            .border(edge, if (active) colors.accent else colors.line, FieldShape)
            .padding(edge),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(44.dp)
                .background(if (active) colors.tint else colors.sunken)
                .selectable(active, role = Role.Tab, onClick = onChoose)
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            StateIcon(pane.state, 16.dp)
            Text(pane.name, style = NyxType.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.weight(1f).fillMaxWidth()) { content() }
    }
}

/** What a pane is doing, in words, in the place of its live content. */
@Composable
fun PaneStateCard(pane: Pane) = Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        StatusChip(pane.state.status, paneStatus(pane, LocalNow.current, rememberWords()))
        val asks = if (pane.hasDialog) stringResource(R.string.dialog_open) else pane.question
        asks?.takeIf { it.isNotBlank() }?.let {
            Text(it, style = NyxType.body, color = Nyx.colors.muted, textAlign = TextAlign.Center)
        }
    }
}
