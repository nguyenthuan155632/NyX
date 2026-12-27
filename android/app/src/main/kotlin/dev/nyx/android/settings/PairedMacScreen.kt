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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
            info?.pairedAt?.let { "Paired on" to day(it) },
            listOfNotNull(info?.host, info?.address).joinToString().ifEmpty { null }?.let { "Address" to it },
            info?.lastSeen?.let { "Last seen" to moment(it, now) },
        )
        if (rows.isNotEmpty()) {
            SettingsGroup(null) {
                rows.forEachIndexed { index, (title, value) ->
                    if (index > 0) RowDivider()
                    ListRow(title, note = value)
                }
            }
        }
        if (paneSize != null) SettingsGroup("When I open a pane", Modifier.selectableGroup()) {
            for (size in PaneSize.entries) {
                if (size.ordinal > 0) RowDivider()
                ChoiceRow(size.label, size.note, size == paneSize) { onPaneSize(size) }
            }
        }
        DangerButton("Unpair this Mac") { unpairing = true }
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
            macLine(status, now),
            style = NyxType.note.copy(fontSize = 15.sp, lineHeight = 21.sp),
            color = colors.muted,
        )
    }
}

@Composable
private fun UnpairSheet(macName: String, onUnpair: () -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss) { close ->
    Text(
        "Unpair $macName?",
        Modifier.semantics { heading() },
        style = NyxType.title.copy(fontSize = 28.sp, lineHeight = 32.sp),
    )
    Text(
        "This phone loses access at once. Your tabs and agents keep running on the Mac. " +
            "To come back you’ll need a new code.",
        style = NyxType.note.copy(lineHeight = 24.sp),
        color = Nyx.colors.muted,
    )
    DangerButton("Unpair") { close(onUnpair) }
    NyxButton("Keep it", { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
}
