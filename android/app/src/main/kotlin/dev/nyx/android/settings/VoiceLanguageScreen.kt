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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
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
) = SettingsPage("Voice language", bottom, onBack) {
    var typed by rememberSaveable { mutableStateOf("") }
    val all = offer?.let { it.ready + it.downloadable + it.downloading }.orEmpty()
    if (all.size > SearchFrom) {
        NyxField(typed, { typed = it }, label = "Find a language", placeholder = "Find a language")
    }
    // A language chosen earlier stays in the list, whatever the recogniser says today.
    val ready = findLanguages((offer?.ready.orEmpty() + listOfNotNull(chosen.takeIf { it !in all })).distinct(), typed)
    val missing = findLanguages(offer?.downloadable.orEmpty() + offer?.downloading.orEmpty(), typed)

    SettingsGroup(null, Modifier.selectableGroup()) {
        ChoiceRow("Same as phone", languageName(phone), chosen == null) { onChoose(null) }
        for (tag in ready) {
            RowDivider()
            ChoiceRow(languageName(tag), chosen = tag == chosen) { onChoose(tag) }
        }
    }
    if (missing.isNotEmpty()) {
        SettingsGroup("Not on this phone yet") {
            missing.forEachIndexed { index, tag ->
                if (index > 0) RowDivider()
                val coming = tag in offer?.downloading.orEmpty()
                ListRow(languageName(tag), onClick = if (coming) null else ({ onDownload(tag) })) {
                    Text(
                        if (coming) "Downloading" else "Download",
                        style = NyxType.label,
                        color = if (coming) Nyx.colors.muted else Nyx.colors.onTint,
                    )
                }
            }
        }
    }
    val note = when {
        offer == null -> "Asking the speech recogniser for its languages."
        all.isEmpty() -> "The speech recogniser of this phone doesn’t tell its languages. It is asked for the one chosen here."
        ready.isEmpty() && missing.isEmpty() -> "No language with that name."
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
