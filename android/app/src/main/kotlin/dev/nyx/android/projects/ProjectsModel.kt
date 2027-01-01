package dev.nyx.android.projects

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.AppContainer
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.ProjectFolder
import dev.nyx.android.link.Projects
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The folders with projects of the Mac, and one change to them at a time. */
class ProjectsModel(private val tabs: () -> TabsLink, private val words: Words) : ViewModel() {
    var all by mutableStateOf<Loaded<Projects>>(Loaded.Loading)
        private set

    /** What is typed for the next one. It stays until the Mac has taken it. */
    var path by mutableStateOf("")
        private set

    /** What the Mac says to the last change that it did not make. */
    var refused by mutableStateOf<String?>(null)
        private set

    /** A change is on its way. */
    var busy by mutableStateOf(false)
        private set

    /** How often there were others than before: what can be chosen for a session is not the same then. */
    var changes by mutableIntStateOf(0)
        private set

    private var reading: Job? = null

    fun type(text: String) {
        path = text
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
        if (typed.isNotEmpty()) change({ addProjects(typed) }) { if (path.trim() == typed) path = "" }
    }

    fun remove(folder: ProjectFolder) = change({ removeProjects(folder.id) }) {}

    private fun change(what: suspend TabsLink.() -> Result<Projects>, done: () -> Unit) {
        if (busy) return
        busy = true
        refused = null
        reading?.cancel()
        viewModelScope.launch {
            val result = try {
                tabs().what()
            } finally {
                busy = false
            }
            result.fold({
                show(it)
                done()
            }) {
                refused = notDone(it).text(words)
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
}

/** That of the page which calls this. */
@Composable
fun projectsModel(container: AppContainer, sampling: Boolean): ProjectsModel =
    viewModel(key = "projects $sampling") { ProjectsModel({ container.tabs }, container.words) }
