package dev.nyx.android.home.tabs

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.agent.NewSessions
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.words.notDone
import dev.nyx.android.words.rememberWords
import kotlinx.coroutines.launch

/** What the workspace screen can do with tabs. Each is null while the Mac has no way to do it. */
class TabsActions(val newSession: ((window: Long) -> Unit)?, val menu: TabMenuActions?)

/** Draws the sheets for the tabs over the workspace screen, and gives what opens them. [say] is for what has no sheet. */
@Composable
fun tabsHost(
    tabs: TabsLink,
    sessions: NewSessions,
    store: SettingsStore,
    workspace: Workspace?,
    online: Boolean,
    startsSessions: Boolean,
    hasMenu: Boolean,
    newTab: (window: Long) -> Unit,
    say: (String) -> Unit,
): TabsActions {
    var place by rememberSaveable(stateSaver = PlaceSaver) { mutableStateOf(null) }
    var opened by rememberSaveable { mutableIntStateOf(0) }
    var renaming by rememberSaveable { mutableStateOf<Long?>(null) }
    var closing by remember { mutableStateOf<Closing?>(null) }
    var refused by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val words = rememberWords()
    fun tab(id: Long): Tab? = workspace?.windows.orEmpty().flatMap { it.tabs }.find { it.id == id }

    /** One thing at a time: a second tap while the first is on its way does nothing. */
    fun <T> ask(what: suspend () -> Result<T>, failed: (String) -> Unit, done: (T) -> Unit) {
        if (busy) return
        busy = true
        refused = null
        scope.launch {
            try {
                what().fold(done) { failed(notDone(it).text(words)) }
            } finally {
                busy = false
            }
        }
    }

    fun close(tab: Tab, force: Boolean) = ask({ tabs.close(tab.id, force) }, { if (force) refused = it else say(it) }) {
        closing = (it as? TabClosing.Running)?.let { running -> Closing(tab.id, tab.title, running) }
    }

    place?.let { at ->
        // Each time anew: what was written for the last one may still be kept from when its page was left.
        key(opened) { SessionHost(at, tabs, sessions, store, online, newTab) { place = null } }
    }
    renaming?.let { id ->
        // It was closed on the Mac.
        val title = tab(id)?.title ?: return@let LaunchedEffect(id) { renaming = null }
        RenameSheet(title, online, busy, refused, { name -> ask({ tabs.rename(id, name) }, { refused = it }) { renaming = null } }) { renaming = null }
    }
    closing?.let { at ->
        val found = tab(at.tab) ?: return@let LaunchedEffect(at) { closing = null }
        CloseTabSheet(at.title, at.running, online, busy, refused, { close(found, force = true) }) { closing = null }
    }

    val begin = { at: SessionPlace ->
        sessions.forgetRefusal()
        opened++
        place = at
    }
    return TabsActions(
        newSession = if (startsSessions) ({ window -> begin(SessionPlace(window)) }) else null,
        menu = if (!hasMenu) null else TabMenuActions(
            rename = {
                refused = null
                renaming = it.id
            },
            resetName = { ask({ tabs.rename(it.id, "") }, say) {} },
            close = { close(it, force = false) },
            newSession = if (startsSessions) ({ window, tab -> begin(SessionPlace(window, tab.folder)) }) else null,
        ),
    )
}

/** Something runs in the [tab]. */
private class Closing(val tab: Long, val title: String, val running: TabClosing.Running)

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
    onDismiss: () -> Unit,
) {
    // What is collected can be a moment behind: read as it is now, or a start would look like one that is over.
    sessions.starting.collectAsStateWithLifecycle().value
    sessions.refused.collectAsStateWithLifecycle().value
    val starting = NewSessions.TABS in sessions.starting.value
    val refused = sessions.refused.value
    val settings by store.settings.collectAsStateWithLifecycle()
    val words = rememberWords()
    var started by rememberSaveable { mutableStateOf(false) }
    // The app went to what was started, and this is the way back from there.
    val over = started && !starting && refused == null
    LaunchedEffect(over) { if (over) onDismiss() }
    if (over) return

    var options by remember { mutableStateOf<Loaded<SessionOptions>>(Loaded.Loading) }
    var tries by remember { mutableIntStateOf(0) }
    // After a refusal something that was offered may be gone.
    LaunchedEffect(tries, refused, online) {
        if (!online) return@LaunchedEffect
        val read = tabs.options()
        options = read.fold({ Loaded.Ready(it) }, { if (options is Loaded.Ready) options else Loaded.Failed(notDone(it).text(words)) })
    }
    NewSessionSheet(
        place,
        SessionState(options, settings.newSession, starting, refused, online),
        SessionSheetActions(
            choose = store::chooseSession,
            start = {
                sessions.start(it)
                started = true
            },
            readAgain = {
                options = Loaded.Loading
                tries++
            },
            newTab = { newTab(place.window) },
            dismiss = onDismiss,
        ),
    )
}
