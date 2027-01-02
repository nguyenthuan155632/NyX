package dev.nyx.android.council

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.HoldButton
import dev.nyx.android.design.HoldWords
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilRow
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.SessionProgram
import kotlinx.serialization.json.JsonElement

/** What a sheet over a page of a Council is for. */
internal enum class CouncilSheet { More, Landing, OwnWords, Reject, Reopen }

@Composable
private fun TextSheet(title: String, note: String, start: String, close: () -> Unit, button: @Composable ColumnScope.(text: String, leave: (() -> Unit) -> Unit) -> Unit) =
    NyxSheet(close, title) { leave ->
        var text by rememberSaveable { mutableStateOf(start) }
        Text(note, style = NyxType.stateText, color = Nyx.colors.muted)
        NyxField(text, { text = it }, title, "", singleLine = false, minLines = 3, maxLines = 8, fill = Nyx.colors.background)
        button(text, leave)
    }

/** The words of the person. They bind nothing before they are decided for. */
@Composable
internal fun OwnWordsSheet(start: String, enabled: Boolean, close: () -> Unit, onDone: (String) -> Unit) =
    TextSheet(stringResource(R.string.council_own_words), stringResource(R.string.council_own_words_note), start, close) { text, leave ->
        NyxButton(stringResource(R.string.council_use_words), { leave { onDone(text.trim()) } }, Modifier.fillMaxWidth(), size = ButtonSize.Main, enabled = enabled && text.isNotBlank() && text.trim() != start.trim())
    }

/** The reason may be empty. */
@Composable
internal fun RejectSheet(row: CouncilRow, enabled: Boolean, close: () -> Unit, onDone: (JsonElement) -> Unit) =
    TextSheet(stringResource(R.string.council_reject), stringResource(R.string.council_reject_note), "", close) { text, leave ->
        val words = HoldWords(stringResource(R.string.council_hold_reject), stringResource(R.string.council_reject), stringResource(R.string.council_confirm))
        HoldButton(row.revision, words, { leave { onDone(CouncilDo.rule(row, false, text.trim())) } }, enabled = enabled)
    }

@Composable
internal fun ReopenSheet(row: CouncilRow, enabled: Boolean, close: () -> Unit, onDone: (JsonElement) -> Unit) =
    TextSheet(stringResource(R.string.council_reopen), stringResource(R.string.council_reopen_note), "", close) { text, leave ->
        NyxButton(stringResource(R.string.council_reopen), { leave { onDone(CouncilDo.reopen(row.id, text.trim())) } }, Modifier.fillMaxWidth(), size = ButtonSize.Main, enabled = enabled && text.isNotBlank())
    }

/** What is seldom done to a whole Council. */
@Composable
internal fun MoreSheet(view: CouncilView, enabled: Boolean, close: () -> Unit, openPlan: () -> Unit, onDo: (JsonElement) -> Unit) =
    NyxSheet(close, stringResource(R.string.council_more)) { leave ->
        NyxButton(stringResource(R.string.council_plan), { leave(openPlan) }, Modifier.fillMaxWidth(), ButtonLook.Neutral)
        Text(stringResource(R.string.council_freeze_note), style = NyxType.small, color = Nyx.colors.muted)
        val freeze = if (view.frozen) R.string.council_unfreeze else R.string.council_freeze
        NyxButton(stringResource(freeze), { leave { onDo(CouncilDo.freeze(null, !view.frozen)) } }, Modifier.fillMaxWidth(), ButtonLook.Neutral, enabled = enabled)
        if (view.wakes.allowed) {
            Text(stringResource(R.string.council_wakes_note, view.wakes.left, view.wakes.limit), style = NyxType.small, color = Nyx.colors.muted)
            NyxButton(stringResource(R.string.council_no_waking), { leave { onDo(CouncilDo.noMoreWaking) } }, Modifier.fillMaxWidth(), ButtonLook.Neutral, enabled = enabled)
        } else {
            Text(stringResource(R.string.council_wakes_off), style = NyxType.small, color = Nyx.colors.muted)
        }
    }

/** For an agent that is gone: another takes its place, or the other goes on alone. */
@Composable
internal fun LostSheet(view: CouncilView, seat: String, enabled: Boolean, close: () -> Unit, onDo: (JsonElement) -> Unit) =
    NyxSheet(close, stringResource(R.string.council_need_lost, view.seat(seat)?.name.orEmpty())) { leave ->
        Text(stringResource(R.string.council_lost_note), style = NyxType.stateText, color = Nyx.colors.muted)
        for ((program, text) in listOf(SessionProgram.CLAUDE to R.string.council_replace_claude, SessionProgram.CODEX to R.string.council_replace_codex)) {
            NyxButton(stringResource(text), { leave { onDo(CouncilDo.replace(seat, program)) } }, Modifier.fillMaxWidth(), ButtonLook.Tinted, enabled = enabled)
        }
        NyxButton(stringResource(R.string.council_detach), { leave { onDo(CouncilDo.detach(seat)) } }, Modifier.fillMaxWidth(), ButtonLook.Danger, enabled = enabled)
    }

/** What was joined goes to its branch. It names the commit that the person was shown. */
@Composable
internal fun LandingSheet(view: CouncilView, enabled: Boolean, close: () -> Unit, onDo: (JsonElement) -> Unit) = NyxSheet(close, stringResource(R.string.council_need_land)) { leave ->
    val joined = view.joined ?: return@NyxSheet
    Text(stringResource(R.string.council_land_what, joined.commit.take(8), joined.target), style = NyxType.stateText)
    val checks = when (joined.passed) {
        true -> R.string.council_checks_passed
        false -> R.string.council_checks_failed
        null -> R.string.council_checks_not_run
    }
    Text(stringResource(checks), style = NyxType.smallStrong, color = if (joined.passed == false) Nyx.colors.bad else Nyx.colors.muted)
    val words = HoldWords(stringResource(R.string.council_hold_land), stringResource(R.string.council_land), stringResource(R.string.council_confirm))
    HoldButton(joined, words, { leave { onDo(CouncilDo.land(joined, "merge")) } }, enabled = enabled && joined.passed != false)
    if (joined.passed == false) Text(stringResource(R.string.council_land_on_mac), style = NyxType.small, color = Nyx.colors.muted)
}
