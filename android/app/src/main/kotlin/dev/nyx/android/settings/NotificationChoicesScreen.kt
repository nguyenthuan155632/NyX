package dev.nyx.android.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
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
) = SettingsPage("Notifications", bottom, onBack) {
    if (!allowed) {
        NyxCard(Modifier.fillMaxWidth()) {
            Text("Android doesn’t let NyX notify you yet.", style = NyxType.listTitle)
            NyxButton("Allow notifications", onAllow, Modifier.fillMaxWidth(), ButtonLook.Tinted)
        }
    }
    SettingsGroup("Tell me when") {
        SwitchRow("An agent needs an answer", "Sound and pop-up", choices.needsAnswer) { on ->
            onChange { it.copy(needsAnswer = on) }
        }
        RowDivider()
        SwitchRow("An agent finishes", "Silent", choices.finishes) { on -> onChange { it.copy(finishes = on) } }
        RowDivider()
        SwitchRow("An agent stops with an error", "Sound", choices.stopsWithError) { on ->
            onChange { it.copy(stopsWithError = on) }
        }
        RowDivider()
        SwitchRow("A long command ends", "Over 1 minute", choices.longCommand) { on ->
            onChange { it.copy(longCommand = on) }
        }
    }
    SettingsGroup("Safety") {
        SwitchRow("Answer from the notification", "Approve and Deny buttons", choices.answerFromNotification) { on ->
            onChange { it.copy(answerFromNotification = on) }
        }
        RowDivider()
        SwitchRow(
            "Show questions on the lock screen",
            if (choices.questionsOnLockScreen) {
                "On: anyone who sees the phone can read them"
            } else {
                "Off: only “An agent needs an answer”"
            },
            choices.questionsOnLockScreen,
        ) { on -> onChange { it.copy(questionsOnLockScreen = on) } }
    }
    NyxCard(Modifier.fillMaxWidth()) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            GlyphIcon(Glyphs.QuestionThin, 21.dp, Nyx.colors.muted)
            Text(
                "The small “Connected” notification keeps the link open. " +
                    "Android needs it, so it can’t be turned off, but it stays silent.",
                Modifier.weight(1f),
                style = NyxType.rowText,
                color = Nyx.colors.muted,
            )
        }
    }
}
