package dev.nyx.android.projects

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.AppContainer
import dev.nyx.android.R
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.ProjectFolder
import dev.nyx.android.link.Projects
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Why the Mac did not make a change. It was asked for [about], a path, and for the folder with this [id] when that was to be taken
 * out. It was [missed] when the folders were not in view by then.
 */
class ProjectsRefusal(val about: String, val id: String?, val why: String, val missed: Boolean)

/**
 * The folders with projects of the Mac, and one change to them at a time. A change lives in [scope], so that its answer is heard
 * also when the page was left. [say] is for a refusal that has no place to stand any more.
 */
class ProjectsModel(
    private val tabs: () -> TabsLink,
    private val words: Words,
    private val scope: CoroutineScope,
    private val say: (String) -> Unit,
    private val saved: SavedStateHandle,
) : ViewModel() {
    var all by mutableStateOf<Loaded<Projects>>(Loaded.Loading)
        private set

    /** What is typed for the next one. It stays until the Mac has taken it, also when the system ends the app. */
    var path by mutableStateOf(saved.get<String>(PATH).orEmpty())
        private set

    /** What the Mac says to the last change that it did not make. */
    var refused by mutableStateOf<ProjectsRefusal?>(null)
        private set

    /** A change is on its way. */
    var busy by mutableStateOf(false)
        private set

    /** How often there were others than before, or may have been: what can be chosen for a session is not the same then. */
    var changes by mutableIntStateOf(0)
        private set

    /** The folders are in view. */
    var inView = false

    /** The sheet for a new session is open, which has a place for what was [missed][ProjectsRefusal.missed]. */
    var hasSheet = false

    private var reading: Job? = null

    fun type(text: String) {
        keep(text)
        refused = null
    }

    /** The person comes here anew. */
    fun begin() {
        if (!busy) type("")
    }

    fun read() {
        // The answer to that has all of them too, and is newer.
        if (busy) return
        reading?.cancel()
        reading = viewModelScope.launch {
            tabs().projects().fold(::show) { if (all !is Loaded.Ready) all = Loaded.Failed(notDone(it).text(words)) }
        }
    }

    fun readAgain() {
        all = Loaded.Loading
        read()
    }

    fun add() {
        val typed = path.trim()
        if (typed.isNotEmpty()) change(typed, null, { addProjects(typed) }) { if (path.trim() == typed) keep("") }
    }

    fun remove(folder: ProjectFolder) = change(folder.label, folder.id, { removeProjects(folder.id) }) {}

    private fun change(about: String, id: String?, what: suspend TabsLink.() -> Result<Projects>, done: () -> Unit) {
        if (busy) return
        busy = true
        refused = null
        reading?.cancel()
        scope.launch {
            val result = try {
                tabs().what()
            } finally {
                busy = false
            }
            result.fold({
                all = Loaded.Ready(it)
                // Also when nobody knows what there was before.
                changes++
                done()
            }) {
                refuse(ProjectsRefusal(about, id, notDone(it).text(words), missed = !inView))
                // It may have been done all the same, or another phone was faster.
                read()
            }
        }
    }

    private fun show(now: Projects) {
        val before = all.valueOrNull()
        all = Loaded.Ready(now)
        if (before != null && before != now) changes++
    }

    private fun refuse(refusal: ProjectsRefusal) {
        if (inView || hasSheet) refused = refusal else say(refusal.named(words))
    }

    private fun keep(text: String) {
        path = text
        saved[PATH] = text
    }

    private companion object {
        const val PATH = "path"
    }
}

/** For where it does not stand beside what it is about. */
fun ProjectsRefusal.named(words: Words): String = words.text(R.string.projects_about, about, why)

/** That of the page which calls this. */
@Composable
fun projectsModel(container: AppContainer, sampling: Boolean): ProjectsModel =
    viewModel(key = "projects $sampling") {
        ProjectsModel({ container.tabs }, container.words, container.scope, container::hint, createSavedStateHandle())
    }
