package dev.nyx.android.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider

/** [allowed] is whether Android lets the app notify at all. */
@Composable
fun NotificationChoicesScreen(
    choices: NotificationChoices,
    allowed: Boolean,
    bottom: Dp,
    onBack: () -> Unit,
    onAllow: () -> Unit,
    onChange: ((NotificationChoices) -> NotificationChoices) -> Unit,
) = SettingsPage(stringResource(R.string.settings_notifications), bottom, onBack) {
    if (!allowed) {
        NyxCard(Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.settings_notify_blocked), style = NyxType.listTitle)
            NyxButton(stringResource(R.string.allow_notifications), onAllow, Modifier.fillMaxWidth(), ButtonLook.Tinted)
        }
    }
    SettingsGroup(stringResource(R.string.settings_tell_when)) {
        SwitchRow(stringResource(R.string.settings_needs_answer), stringResource(R.string.settings_needs_answer_note), choices.needsAnswer) { on ->
            onChange { it.copy(needsAnswer = on) }
        }
        RowDivider()
        SwitchRow(stringResource(R.string.settings_finishes), stringResource(R.string.settings_finishes_note), choices.finishes) { on -> onChange { it.copy(finishes = on) } }
        RowDivider()
        SwitchRow(stringResource(R.string.settings_error), stringResource(R.string.settings_error_note), choices.stopsWithError) { on ->
            onChange { it.copy(stopsWithError = on) }
        }
        RowDivider()
        SwitchRow(stringResource(R.string.settings_long_command), stringResource(R.string.settings_long_command_note), choices.longCommand) { on ->
            onChange { it.copy(longCommand = on) }
        }
        RowDivider()
        SwitchRow(stringResource(R.string.settings_pictures), stringResource(R.string.settings_pictures_note), choices.progressPictures) { on ->
            onChange { it.copy(progressPictures = on) }
        }
    }
    SettingsGroup(stringResource(R.string.settings_safety)) {
        SwitchRow(stringResource(R.string.settings_answer_there), stringResource(R.string.settings_answer_there_note), choices.answerFromNotification) { on ->
            onChange { it.copy(answerFromNotification = on) }
        }
        RowDivider()
        SwitchRow(
            stringResource(R.string.settings_lock_screen),
            if (choices.questionsOnLockScreen) {
                stringResource(R.string.settings_lock_screen_on)
            } else {
                stringResource(R.string.settings_lock_screen_off)
            },
            choices.questionsOnLockScreen,
        ) { on -> onChange { it.copy(questionsOnLockScreen = on) } }
    }
    NyxCard(Modifier.fillMaxWidth()) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            GlyphIcon(Glyphs.QuestionThin, 21.dp, Nyx.colors.muted)
            Text(
                stringResource(R.string.settings_link_notice),
                Modifier.weight(1f),
                style = NyxType.rowText,
                color = Nyx.colors.muted,
            )
        }
    }
}
