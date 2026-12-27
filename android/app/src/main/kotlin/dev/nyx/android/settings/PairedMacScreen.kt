package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.MacInfo
import dev.nyx.android.words.hours24
import dev.nyx.android.words.rememberWords

@Composable
fun PairedMacScreen(
    macName: String,
    info: MacInfo?,
    status: MacStatus,
    /** Null when the panes keep the size they have on the Mac anyway. */
    paneSize: PaneSize?,
    now: Long,
    bottom: Dp,
    onBack: () -> Unit,
    onPaneSize: (PaneSize) -> Unit,
    onUnpair: () -> Unit,
) {
    var unpairing by rememberSaveable { mutableStateOf(false) }
    SettingsPage("", bottom, onBack) {
        MacHeading(macName, status, now)
        val rows = listOfNotNull(
            info?.pairedAt?.let { stringResource(R.string.settings_paired_on) to day(it) },
            listOfNotNull(info?.host, info?.address).joinToString().ifEmpty { null }?.let { stringResource(R.string.settings_address) to it },
            info?.lastSeen?.let { stringResource(R.string.settings_last_seen) to moment(it, now, hours24()) },
        )
        if (rows.isNotEmpty()) {
            SettingsGroup(null) {
                rows.forEachIndexed { index, (title, value) ->
                    if (index > 0) RowDivider()
                    ListRow(title, note = value)
                }
            }
        }
        if (paneSize != null) SettingsGroup(stringResource(R.string.settings_open_pane), Modifier.selectableGroup()) {
            for (size in PaneSize.entries) {
                if (size.ordinal > 0) RowDivider()
                ChoiceRow(stringResource(size.label), stringResource(size.note), size == paneSize) { onPaneSize(size) }
            }
        }
        DangerButton(stringResource(R.string.settings_unpair_this)) { unpairing = true }
    }
    if (unpairing) UnpairSheet(macName, onUnpair, onDismiss = { unpairing = false })
}

@Composable
private fun MacHeading(macName: String, status: MacStatus, now: Long) = Column(
    Modifier.padding(start = 4.dp, end = 4.dp, top = 4.dp, bottom = 8.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    val colors = Nyx.colors
    Box(
        Modifier.size(72.dp).background(colors.sunken, RoundedCornerShape(24.dp)),
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(Glyphs.Laptop, 36.dp, colors.ink) }
    Text(macName, Modifier.semantics { heading() }, style = NyxType.title)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val dot = when (status) {
            is MacStatus.Connected -> colors.good
            is MacStatus.Connecting -> colors.busy
            else -> colors.bad
        }
        Box(Modifier.size(8.dp).background(dot, CircleShape))
        Text(
            macLine(status, now, rememberWords(), hours24()),
            style = NyxType.note.copy(fontSize = 15.sp, lineHeight = 21.sp),
            color = colors.muted,
        )
    }
}

@Composable
private fun UnpairSheet(macName: String, onUnpair: () -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss) { close ->
    Text(
        stringResource(R.string.settings_unpair_ask, macName),
        Modifier.semantics { heading() },
        style = NyxType.stateTitle,
    )
    Text(
        stringResource(R.string.settings_unpair_text),
        style = NyxType.note.copy(lineHeight = 24.sp),
        color = Nyx.colors.muted,
    )
    DangerButton(stringResource(R.string.settings_unpair)) { close(onUnpair) }
    NyxButton(stringResource(R.string.keep_it), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
}
