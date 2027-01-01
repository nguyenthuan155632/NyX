package dev.nyx.android.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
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
import dev.nyx.android.words.hours24
import dev.nyx.android.words.rememberWords

/** Where the rows of the settings lead. */
class SettingsActions(
    val openMac: () -> Unit = {},
    val pair: () -> Unit = {},
    val retry: () -> Unit = {},
    val theme: () -> Unit = {},
    val smoothScrolling: (Boolean) -> Unit = {},
    val terminalText: () -> Unit = {},
    val keyRow: () -> Unit = {},
    val notifications: () -> Unit = {},
    val voiceLanguage: () -> Unit = {},
    val useEnglish: () -> Unit = {},
    val downloadVoice: () -> Unit = {},
    val lookRefresh: () -> Unit = {},
    /** Null while the Mac takes no pictures. */
    val pictureSize: (() -> Unit)? = null,
    /** To the folders with projects. Null while the Mac has none. */
    val projects: (() -> Unit)? = null,
)

@Composable
fun SettingsScreen(
    mac: MacStatus,
    settings: Settings,
    voice: VoiceStatus,
    notificationsAllowed: Boolean,
    now: Long,
    bottom: Dp,
    actions: SettingsActions,
) = SettingsColumn(bottom, spacing = 12.dp, top = 8.dp) {
    val words = rememberWords()
    Text(
        stringResource(R.string.main_settings),
        Modifier.padding(start = 4.dp, end = 4.dp, bottom = 2.dp).semantics { heading() },
        style = NyxType.headline,
    )
    SettingsGroup(stringResource(R.string.settings_paired_macs)) { MacRows(mac, now, actions) }
    SettingsGroup(stringResource(R.string.settings_look)) {
        ListRow(stringResource(R.string.settings_theme), note = stringResource(settings.theme.label), glyph = Glyphs.Moon, onClick = actions.theme)
        RowDivider(afterGlyph = true)
        SwitchRow(
            stringResource(R.string.settings_smooth),
            stringResource(R.string.settings_smooth_note),
            settings.smoothScrolling,
            Glyphs.Waves,
            actions.smoothScrolling,
        )
        RowDivider(afterGlyph = true)
        ListRow(
            stringResource(R.string.settings_terminal_text),
            note = terminalLine(settings.terminal, words),
            glyph = Glyphs.Letters,
            onClick = actions.terminalText,
        )
        RowDivider(afterGlyph = true)
        ListRow(stringResource(R.string.settings_key_row), note = keyRowLine(settings.keyRow, words), glyph = Glyphs.Prompt, onClick = actions.keyRow)
    }
    // The design leaves these out while there is no Mac to hear from.
    if (mac is MacStatus.Connected || mac is MacStatus.Connecting) {
        SettingsGroup(stringResource(R.string.settings_agents)) {
            ListRow(
                stringResource(R.string.settings_notifications),
                note = notificationsLine(settings.notifications, notificationsAllowed, words),
                glyph = Glyphs.Bell,
                onClick = actions.notifications,
            )
            RowDivider(afterGlyph = true)
            ListRow(stringResource(R.string.settings_voice_language), note = voice.line, glyph = Glyphs.Microphone, onClick = actions.voiceLanguage)
            if (voice.missing) MissingVoice(voice, actions)
            if (actions.pictureSize != null) {
                RowDivider(afterGlyph = true)
                ListRow(
                    stringResource(R.string.settings_picture_size),
                    note = stringResource(settings.pictureSize.label),
                    glyph = Glyphs.Picture,
                    onClick = actions.pictureSize,
                )
            }
            if (actions.projects != null) {
                RowDivider(afterGlyph = true)
                ListRow(stringResource(R.string.projects_title), note = stringResource(R.string.projects_note), glyph = Glyphs.Folder, onClick = actions.projects)
            }
        }
        SettingsGroup(stringResource(R.string.settings_looking)) {
            ListRow(
                stringResource(R.string.settings_refresh),
                note = stringResource(settings.lookRefresh.label),
                glyph = Glyphs.Clock,
                onClick = actions.lookRefresh,
            )
        }
    }
}

@Composable
private fun ColumnScope.MacRows(mac: MacStatus, now: Long, actions: SettingsActions) {
    val line = macLine(mac, now, rememberWords(), hours24())
    when (mac) {
        MacStatus.None -> ListRow(stringResource(R.string.pair_a_mac), note = line, glyph = Glyphs.Plus, onClick = actions.pair)
        is MacStatus.Connecting -> ListRow(
            mac.name,
            note = line,
            glyph = Glyphs.Laptop,
            onClick = actions.openMac,
            trailing = { GlyphIcon(Glyphs.Working, 20.dp, Nyx.colors.muted) },
        )
        is MacStatus.Connected -> {
            ListRow(mac.name, note = line, glyph = Glyphs.Laptop, onClick = actions.openMac)
            RowDivider(afterGlyph = true)
            ListRow(stringResource(R.string.settings_pair_another), glyph = Glyphs.Plus, onClick = actions.pair)
        }
        is MacStatus.Offline -> {
            ListRow(mac.name, note = line, glyph = Glyphs.Laptop, onClick = actions.openMac)
            RowDivider(afterGlyph = true)
            Row(
                Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 17.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GlyphIcon(Glyphs.Globe, 22.dp, Nyx.colors.onTint)
                Text(
                    stringResource(R.string.settings_check_tailscale),
                    Modifier.weight(1f),
                    style = NyxType.rowText,
                )
            }
            RowDivider(afterGlyph = true)
            ListRow(stringResource(R.string.try_again), glyph = Glyphs.Refresh, onClick = actions.retry)
        }
    }
}

@Composable
private fun MissingVoice(voice: VoiceStatus, actions: SettingsActions) = Row(
    Modifier.padding(start = 17.dp, end = 17.dp, top = 4.dp, bottom = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(10.dp),
) {
    if (voice.canBeEnglish) NyxButton(stringResource(R.string.settings_use_english), actions.useEnglish, Modifier.weight(1f), ButtonLook.Outlined)
    NyxButton(
        if (voice.downloading) stringResource(R.string.settings_downloading) else stringResource(R.string.settings_download),
        actions.downloadVoice,
        Modifier.weight(1f),
        ButtonLook.Tinted,
        enabled = !voice.downloading,
    )
}

@Composable
fun ThemeSheet(theme: ThemeChoice, onChoose: (ThemeChoice) -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss) {
    Text(stringResource(R.string.settings_theme), Modifier.semantics { heading() }, style = NyxType.question)
    SettingsGroup(null, Modifier.selectableGroup()) {
        for (choice in ThemeChoice.entries) {
            if (choice.ordinal > 0) RowDivider()
            ChoiceRow(stringResource(choice.label), chosen = choice == theme) { onChoose(choice) }
        }
    }
}

@Composable
fun PictureSizeSheet(size: PictureSize, onChoose: (PictureSize) -> Unit, onDismiss: () -> Unit) =
    NyxSheet(onDismiss, stringResource(R.string.settings_picture_size)) {
        SettingsGroup(null, Modifier.selectableGroup()) {
            for (choice in PictureSize.entries) {
                if (choice.ordinal > 0) RowDivider()
                ChoiceRow(stringResource(choice.label), stringResource(choice.note), chosen = choice == size) { onChoose(choice) }
            }
        }
    }

/** The link holds one Mac, so another one has to take its place. */
@Composable
fun OneMacSheet(macName: String, onOpenMac: () -> Unit, onDismiss: () -> Unit) = NyxSheet(onDismiss) { close ->
    Text(stringResource(R.string.settings_one_mac), Modifier.semantics { heading() }, style = NyxType.question)
    Text(
        stringResource(R.string.settings_one_mac_text, macName),
        style = NyxType.note,
        color = Nyx.colors.muted,
    )
    Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        NyxButton(stringResource(R.string.settings_show_mac, macName), { close(onOpenMac) }, Modifier.fillMaxWidth())
        NyxButton(stringResource(R.string.not_now), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
    }
}
