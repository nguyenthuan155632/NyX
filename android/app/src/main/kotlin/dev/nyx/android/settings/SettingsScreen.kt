package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType

@Composable
fun SettingsScreen(macName: String, online: Boolean, themes: ThemeStore, bottom: Dp, onUnpair: () -> Unit) {
    val theme by themes.choice.collectAsStateWithLifecycle()
    var unpairing by rememberSaveable { mutableStateOf(false) }
    SettingsContent(macName, online, theme, bottom, themes::choose, onUnpair = { unpairing = true })
    if (unpairing) UnpairSheet(macName, onUnpair, onDismiss = { unpairing = false })
}

@Composable
fun SettingsContent(
    macName: String,
    online: Boolean,
    theme: ThemeChoice,
    bottom: Dp,
    onTheme: (ThemeChoice) -> Unit,
    onUnpair: () -> Unit,
) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier
                .widthIn(max = 640.dp)
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 16.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                "Settings",
                Modifier.padding(horizontal = 4.dp, vertical = 2.dp).semantics { heading() },
                style = NyxType.headline,
            )
            Section("Paired Mac")
            NyxCard(Modifier.fillMaxWidth(), spacing = 14.dp) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(macName, style = NyxType.cardTitle)
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(7.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val colors = Nyx.colors
                        Box(Modifier.size(8.dp).background(if (online) colors.good else colors.busy, CircleShape))
                        Text(
                            if (online) "Connected" else "Reconnecting",
                            style = NyxType.small,
                            color = colors.muted,
                        )
                    }
                }
                NyxButton("Unpair", onUnpair, Modifier.fillMaxWidth(), ButtonLook.Outlined)
            }
            Section("Appearance")
            NyxCard(Modifier.fillMaxWidth().selectableGroup(), spacing = 0.dp, padding = 4.dp) {
                for (choice in ThemeChoice.entries) {
                    if (choice.ordinal > 0) Divider()
                    ThemeRow(choice, choice == theme, onTheme)
                }
            }
        }
    }
}

@Composable
private fun Section(title: String) = Text(
    title,
    Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp).semantics { heading() },
    style = NyxType.label,
    color = Nyx.colors.muted,
)

@Composable
private fun ThemeRow(choice: ThemeChoice, selected: Boolean, onTheme: (ThemeChoice) -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(selected, role = Role.RadioButton, onClick = { onTheme(choice) })
            .heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(choice.label, Modifier.weight(1f), style = NyxType.paneName)
        Box(
            Modifier.size(20.dp).border(if (selected) 6.dp else 1.5.dp, if (selected) colors.accent else colors.muted, CircleShape),
        )
    }
}

@Composable
private fun UnpairSheet(macName: String, onUnpair: () -> Unit, onDismiss: () -> Unit) {
    NyxSheet(onDismiss) { close ->
        Text("Unpair $macName?", Modifier.semantics { heading() }, style = NyxType.question)
        Text(
            "This phone will no longer see its tabs. To come back you need a new code from the Mac.",
            style = NyxType.note,
            color = Nyx.colors.muted,
        )
        Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            NyxButton("Unpair", { close(onUnpair) }, Modifier.fillMaxWidth())
            NyxButton("Keep it", { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
    }
}
