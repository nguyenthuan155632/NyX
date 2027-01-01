package dev.nyx.android.home.tabs

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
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
    /** Why the [options] were not read again, and are those from before. */
    val unread: String? = null,
    /** What the Mac says to a change of the folders with projects, when they are not in view any more. */
    val missed: String? = null,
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

/**
 * Asks where, what and with which first prompt. One button starts it. [projects] draws the folders with projects, which then can be
 * changed from here. It is null while the Mac has none.
 */
@Composable
fun NewSessionSheet(place: SessionPlace, state: SessionState, actions: SessionSheetActions, projects: (@Composable ColumnScope.() -> Unit)? = null) {
    var folder by rememberSaveable { mutableStateOf<String?>(null) }
    var prompt by rememberSaveable { mutableStateOf("") }
    var picking by rememberSaveable { mutableStateOf<Pick?>(null) }
    var adding by rememberSaveable { mutableStateOf(false) }
    val onAdd = if (projects != null) ({ adding = true }) else null
    LaunchedEffect(state.unsent) {
        val unsent = state.unsent ?: return@LaunchedEffect
        prompt = listOf(unsent, prompt).filter { it.isNotBlank() }.joinToString("\n")
        actions.takeUnsent()
    }
    val changes = adding && projects != null
    NyxSheet(
        actions.dismiss,
        if (picking == null && !changes) stringResource(R.string.new_session) else null,
        // A list to choose from scrolls by itself.
        scrolls = picking == null || changes,
    ) { close ->
        if (adding && projects != null) {
            SheetStep(stringResource(R.string.projects_title)) { adding = false }
            return@NyxSheet projects()
        }
        val options = when (val read = state.options) {
            Loaded.Loading -> return@NyxSheet Reading()
            is Loaded.Failed -> {
                Refusal(state.missed)
                return@NyxSheet Instead(read.message, R.string.try_again, actions.readAgain)
            }
            is Loaded.Ready -> read.value
        }
        val form = formOf(options, state.last, folder, place.folder, onlyOpen = projects != null)
        if (options.folders.isEmpty() || form.program == null) {
            NotAsNew(state, actions.readAgain)
            Instead(stringResource(R.string.session_no_folder), R.string.home_new_tab) { close(actions.newTab) }
            if (onAdd != null) NyxButton(stringResource(R.string.projects_add_from_session), onAdd, Modifier.fillMaxWidth(), ButtonLook.Tinted)
            return@NyxSheet
        }
        picking?.let { pick ->
            SheetStep(stringResource(pick.label)) { picking = null }
            NotAsNew(state, actions.readAgain)
            val isFolder = pick == Pick.Folder
            val search = stringResource(if (isFolder) R.string.session_search_folders else R.string.session_search)
            return@NyxSheet PickList(form.offers(pick), form.chosen(pick), !isFolder, search, onAdd.takeIf { isFolder }) {
                if (isFolder) folder = it else actions.choose(state.last.with(form, pick, it))
                picking = null
            }
        }
        NotAsNew(state, actions.readAgain)
        Filling(form, prompt, { prompt = it }, { picking = it }, { actions.choose(state.last.copy(program = it)) })
        Refusal(state.refused)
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

private val Pick.label: Int
    get() = when (this) {
        Pick.Folder -> R.string.agent_folder
        Pick.Model -> R.string.agent_info_model
        Pick.Effort -> R.string.agent_info_effort
        Pick.Mode -> R.string.agent_info_mode
    }

/** What can be chosen may not be what the person expects after a change: why, and the way to ask again. */
@Composable
private fun NotAsNew(state: SessionState, onRead: () -> Unit) {
    Refusal(state.missed)
    if (state.unread == null) return
    Refusal(state.unread)
    NyxButton(stringResource(R.string.try_again), onRead, Modifier.fillMaxWidth(), ButtonLook.Outlined)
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
