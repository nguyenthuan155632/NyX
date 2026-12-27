package dev.nyx.android.settings

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider

private const val SearchFrom = 12

/** [chosen] is null while the voice follows the [phone]'s language. */
@Composable
fun VoiceLanguageScreen(
    chosen: String?,
    phone: String,
    offer: VoiceOffer?,
    bottom: Dp,
    onBack: () -> Unit,
    onChoose: (String?) -> Unit,
    onDownload: (String) -> Unit,
) = SettingsPage(stringResource(R.string.settings_voice_language), bottom, onBack) {
    var typed by rememberSaveable { mutableStateOf("") }
    val all = offer?.let { it.ready + it.downloadable + it.downloading }.orEmpty()
    if (all.size > SearchFrom) {
        NyxField(typed, { typed = it }, label = stringResource(R.string.settings_find_language), placeholder = stringResource(R.string.settings_find_language))
    }
    // A language chosen earlier stays in the list, whatever the recogniser says today.
    val ready = findLanguages((offer?.ready.orEmpty() + listOfNotNull(chosen.takeIf { it !in all })).distinct(), typed)
    val missing = findLanguages(offer?.downloadable.orEmpty() + offer?.downloading.orEmpty(), typed)

    SettingsGroup(null, Modifier.selectableGroup()) {
        ChoiceRow(stringResource(R.string.settings_same_as_phone), languageName(phone), chosen == null) { onChoose(null) }
        for (tag in ready) {
            RowDivider()
            ChoiceRow(languageName(tag), chosen = tag == chosen) { onChoose(tag) }
        }
    }
    if (missing.isNotEmpty()) {
        SettingsGroup(stringResource(R.string.settings_voice_missing)) {
            missing.forEachIndexed { index, tag ->
                if (index > 0) RowDivider()
                val coming = tag in offer?.downloading.orEmpty()
                ListRow(languageName(tag), onClick = if (coming) null else ({ onDownload(tag) })) {
                    Text(
                        if (coming) stringResource(R.string.settings_downloading) else stringResource(R.string.settings_download),
                        style = NyxType.label,
                        color = if (coming) Nyx.colors.muted else Nyx.colors.onTint,
                    )
                }
            }
        }
    }
    val note = when {
        offer == null -> stringResource(R.string.settings_voice_asking)
        all.isEmpty() -> stringResource(R.string.settings_voice_untold)
        ready.isEmpty() && missing.isEmpty() -> stringResource(R.string.settings_voice_none)
        else -> null
    }
    if (note != null) {
        Text(
            note,
            Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            style = NyxType.rowText,
            color = Nyx.colors.muted,
        )
    }
}
