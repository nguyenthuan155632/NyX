package dev.nyx.android.home.tabs

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SegmentedControl
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.TabOrder
import dev.nyx.android.settings.ChoiceRow
import dev.nyx.android.settings.SessionChoice
import dev.nyx.android.words.rememberWords

/** Where a new session goes: the id of the window, and the folder that the tab it began from says it is in. */
data class SessionPlace(val window: Long, val folder: String? = null)

/** What the sheet for a new session shows. [refused] is what the Mac says to the last try. */
class SessionState(
    val options: Loaded<SessionOptions>,
    val last: SessionChoice,
    val starting: Boolean,
    val refused: String?,
    val online: Boolean,
    /** The first prompt of one that was not opened, after its sheet was put away. */
    val unsent: String? = null,
)

class SessionSheetActions(
    val choose: (SessionChoice) -> Unit,
    val start: (TabOrder) -> Unit,
    val readAgain: () -> Unit,
    /** An empty tab, where there is nothing to choose from. */
    val newTab: () -> Unit,
    val dismiss: () -> Unit,
    /** The sheet has what was [unsent][SessionState.unsent]. */
    val takeUnsent: () -> Unit = {},
)

/** Asks where, what and with which first prompt. One button starts it. */
@Composable
fun NewSessionSheet(place: SessionPlace, state: SessionState, actions: SessionSheetActions) {
    var folder by rememberSaveable { mutableStateOf<String?>(null) }
    var prompt by rememberSaveable { mutableStateOf("") }
    var picking by rememberSaveable { mutableStateOf<Pick?>(null) }
    LaunchedEffect(state.unsent) {
        val unsent = state.unsent ?: return@LaunchedEffect
        prompt = listOf(unsent, prompt).filter { it.isNotBlank() }.joinToString("\n")
        actions.takeUnsent()
    }
    NyxSheet(actions.dismiss, if (picking == null) stringResource(R.string.new_session) else null) { close ->
        val options = when (val read = state.options) {
            Loaded.Loading -> return@NyxSheet Reading()
            is Loaded.Failed -> return@NyxSheet Instead(read.message, R.string.try_again, actions.readAgain)
            is Loaded.Ready -> read.value
        }
        val form = formOf(options, state.last, folder, place.folder)
        if (options.folders.isEmpty() || form.program == null) {
            return@NyxSheet Instead(stringResource(R.string.session_no_folder), R.string.home_new_tab) { close(actions.newTab) }
        }
        picking?.let { pick ->
            return@NyxSheet Picking(form, pick, onBack = { picking = null }) {
                if (pick == Pick.Folder) folder = it else actions.choose(state.last.with(form, pick, it))
                picking = null
            }
        }
        Filling(form, prompt, { prompt = it }, { picking = it }, { actions.choose(state.last.copy(program = it)) })
        state.refused?.let {
            Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = NyxType.small, color = Nyx.colors.bad)
        }
        NyxButton(
            stringResource(if (state.starting) R.string.new_session_starting else if (form.program.isShell) R.string.session_open_shell else R.string.session_start),
            {
                // After a refusal it is this one or none, also when the person left it as it was.
                folder = form.folder?.id ?: folder
                form.order(place.window, prompt)?.let(actions.start)
            },
            Modifier.fillMaxWidth(),
            size = ButtonSize.Main,
            enabled = state.online && !state.starting && form.folder != null,
        )
    }
}

@Composable
private fun Filling(form: SessionForm, prompt: String, onPrompt: (String) -> Unit, onPick: (Pick) -> Unit, onProgram: (String) -> Unit) {
    val words = rememberWords()
    SegmentedControl(form.options.programs, form.program, { it?.let { chosen -> onProgram(chosen.program) } }) { it?.name(words).orEmpty() }
    ListCard {
        form.asks.forEachIndexed { index, pick ->
            if (index > 0) RowDivider()
            ListRow(stringResource(pick.label), note = form.shown(pick, words), onClick = { onPick(pick) })
        }
    }
    if (form.program?.isShell == true) return
    NyxField(
        prompt,
        onPrompt,
        stringResource(R.string.session_prompt),
        stringResource(R.string.session_prompt),
        singleLine = false,
        minLines = 3,
        maxLines = 8,
        fill = Nyx.colors.background,
    )
}

/** The choices for one thing, in the place of all the others. A tap takes one and leads back. */
@Composable
private fun Picking(form: SessionForm, pick: Pick, onBack: () -> Unit, onChoose: (String?) -> Unit) {
    BackHandler(onBack = onBack)
    Row(Modifier.offset(x = (-12).dp), verticalAlignment = Alignment.CenterVertically) {
        GlyphButton(Glyphs.Back, stringResource(R.string.back), onBack)
        Text(stringResource(pick.label), Modifier.semantics { heading() }, style = NyxType.sheetTitle)
    }
    val chosen = form.chosen(pick)
    ListCard(Modifier.selectableGroup()) {
        // A session is always somewhere.
        if (pick != Pick.Folder) ChoiceRow(stringResource(R.string.session_unset), stringResource(R.string.session_unset_note), chosen == null) { onChoose(null) }
        form.offers(pick).forEachIndexed { index, (id, name) ->
            if (index > 0 || pick != Pick.Folder) RowDivider()
            ChoiceRow(name, chosen = id == chosen) { onChoose(id) }
        }
    }
}

private val Pick.label: Int
    get() = when (this) {
        Pick.Folder -> R.string.agent_folder
        Pick.Model -> R.string.agent_info_model
        Pick.Effort -> R.string.agent_info_effort
        Pick.Mode -> R.string.agent_info_mode
    }

@Composable
private fun Reading() = Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
    SkeletonBar(44.dp, Modifier.fillMaxWidth())
    SkeletonBar(60.dp, Modifier.fillMaxWidth())
    SkeletonBar(60.dp, Modifier.fillMaxWidth())
}

/** Nothing can be chosen: why, and what can be done. */
@Composable
private fun Instead(why: String, action: Int, onAction: () -> Unit) {
    Text(why, style = NyxType.note, color = Nyx.colors.muted)
    NyxButton(stringResource(action), onAction, Modifier.fillMaxWidth(), ButtonLook.Primary, ButtonSize.Main)
}
