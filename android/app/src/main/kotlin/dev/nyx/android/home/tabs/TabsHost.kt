package dev.nyx.android.home.tabs

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.agent.NewSessions
import dev.nyx.android.design.Nyx
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.projects.ProjectsContent
import dev.nyx.android.projects.ProjectsModel
import dev.nyx.android.projects.named
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.words.notDone
import dev.nyx.android.words.rememberWords

/** What the workspace screen can do with tabs. Each is null while the Mac has no way to do it. */
class TabsActions(val newSession: ((window: Long) -> Unit)?, val menu: TabMenuActions?)

/** Draws the sheets for the tabs over the workspace screen, and gives what opens them. [run] is what the Mac calls its run now. */
@Composable
fun tabsHost(
    asked: TabsModel,
    tabs: TabsLink,
    sessions: NewSessions,
    store: SettingsStore,
    workspace: Workspace?,
    run: String?,
    online: Boolean,
    startsSessions: Boolean,
    hasMenu: Boolean,
    newTab: (window: Long) -> Unit,
    /** Null while the Mac has no folders with projects. */
    projects: ProjectsModel? = null,
): TabsActions {
    var place by rememberSaveable(stateSaver = PlaceSaver) { mutableStateOf(null) }
    var opened by rememberSaveable { mutableIntStateOf(0) }

    place?.let { at ->
        // Each time anew: what was written for the last one may still be kept from when its page was left.
        key(opened) {
            SideEffect { sessions.showsSheet(opened) }
            // Also when all of the page goes, as for another pairing: what the Mac says then has no sheet.
            DisposableEffect(Unit) { onDispose { sessions.showsSheet(null) } }
            SessionHost(at, tabs, sessions, store, online, newTab, projects) { place = null }
        }
    }
    TabSheets(asked, workspace, run, online)

    val begin = { at: SessionPlace ->
        sessions.forgetRefusal()
        projects?.begin()
        opened++
        place = at
    }
    return TabsActions(
        newSession = if (startsSessions) ({ window -> begin(SessionPlace(window)) }) else null,
        menu = if (!hasMenu) null else TabMenuActions(
            rename = asked::beginRename,
            resetName = asked::resetName,
            close = { asked.close(it) },
            newSession = if (startsSessions) ({ window, tab -> begin(SessionPlace(window, tab.folder)) }) else null,
        ),
    )
}

/** The name of a tab, and the question whether to close one. Each goes when its tab does. */
@Composable
internal fun TabSheets(asked: TabsModel, workspace: Workspace?, run: String?, online: Boolean) {
    // Nobody knows yet which tabs there are after the system ended the app.
    if (workspace == null) return
    fun find(tab: Long, of: String?) = workspace.windows.flatMap { it.tabs }.find { it.id == tab }.takeIf { of == null || run == null || of == run }
    asked.renaming?.let { at ->
        val tab = find(at.tab, at.run) ?: return@let LaunchedEffect(at) { asked.endRename() }
        // Each time anew, as above.
        key(at.number) { RenameSheet(at.title, tab.title.takeIf { tab.named }, online, asked.busy, asked.refused(at.number), { asked.rename(at, it) }, asked::endRename) }
    }
    asked.closing?.let { at ->
        if (find(at.tab, at.run) == null) return@let LaunchedEffect(at) { asked.endClose() }
        key(at.number) { CloseTabSheet(at.title, at.running, at.changed, online, asked.busy, asked.refused(at.number), { asked.close(at) }, asked::endClose) }
    }
}

private val PlaceSaver = listSaver<SessionPlace?, Any?>(
    save = { if (it == null) emptyList() else listOf(it.window, it.folder) },
    restore = { if (it.isEmpty()) null else SessionPlace(it[0] as Long, it[1] as String?) },
)

@Composable
private fun SessionHost(
    place: SessionPlace,
    tabs: TabsLink,
    sessions: NewSessions,
    store: SettingsStore,
    online: Boolean,
    newTab: (window: Long) -> Unit,
    projects: ProjectsModel?,
    onDismiss: () -> Unit,
) {
    // What is collected can be a moment behind: read as it is now, or a start would look like one that is over.
    sessions.starting.collectAsStateWithLifecycle().value
    sessions.refused.collectAsStateWithLifecycle().value
    val starting = NewSessions.TABS in sessions.starting.value
    val refused = sessions.refused.value
    val unsent by sessions.unsent.collectAsStateWithLifecycle()
    val settings by store.settings.collectAsStateWithLifecycle()
    val words = rememberWords()
    var started by rememberSaveable { mutableStateOf(false) }
    // The app went to what was started, and this is the way back from there.
    val over = started && !starting && refused == null
    LaunchedEffect(over) { if (over) onDismiss() }
    if (over) return

    var options by remember { mutableStateOf<Loaded<SessionOptions>>(Loaded.Loading) }
    // Why what is offered is still that from before.
    var unread by remember { mutableStateOf<String?>(null) }
    var tries by remember { mutableIntStateOf(0) }
    if (projects != null) {
        DisposableEffect(projects) {
            projects.hasSheet = true
            onDispose { projects.hasSheet = false }
        }
    }
    // After a refusal something that was offered may be gone, and with other folders with projects there are others to choose.
    LaunchedEffect(tries, refused, online, projects?.changes) {
        if (!online) return@LaunchedEffect
        unread = null
        tabs.options().fold({ options = Loaded.Ready(it) }) {
            val why = notDone(it).text(words)
            if (options is Loaded.Ready) unread = why else options = Loaded.Failed(why)
        }
    }
    NewSessionSheet(
        place,
        SessionState(options, settings.newSession, starting, refused, online, unsent, unread, projects?.refused?.takeIf { it.missed }?.named(words)),
        SessionSheetActions(
            choose = store::chooseSession,
            start = {
                sessions.start(it)
                started = true
            },
            readAgain = {
                if (options !is Loaded.Ready) options = Loaded.Loading
                tries++
            },
            newTab = { newTab(place.window) },
            dismiss = onDismiss,
            takeUnsent = sessions::takeUnsent,
        ),
        projects?.let { { ProjectsContent(it, online, fill = Nyx.colors.background) } },
    )
}
