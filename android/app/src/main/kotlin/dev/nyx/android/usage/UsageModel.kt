package dev.nyx.android.usage

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.AppContainer
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** How much the agents have used. It is asked for once at a time, as the Mac may take long to answer. */
class UsageModel(private val mac: () -> UsageLink, private val words: Words) : ViewModel() {
    var usage by mutableStateOf<Loaded<Usage>>(Loaded.Loading)
        private set

    /** An answer is on its way. */
    var busy by mutableStateOf(false)
        private set

    /** Why there is nothing newer than [usage], which stays. */
    var refused by mutableStateOf<String?>(null)
        private set

    private var asking: Job? = null

    /** What the Mac knows already is good enough. */
    fun read() = ask(fresh = false)

    /** The person wants to see it anew. */
    fun refresh() = ask(fresh = true)

    fun readAgain() {
        usage = Loaded.Loading
        read()
    }

    /** The Mac is away, and so is its answer. */
    fun lost() {
        asking?.cancel()
        busy = false
        refused = null
    }

    private fun ask(fresh: Boolean) {
        if (busy) return
        busy = true
        refused = null
        asking = viewModelScope.launch {
            mac().usage(fresh).fold({ usage = Loaded.Ready(it) }) {
                val why = notDone(it).text(words)
                if (usage is Loaded.Ready) refused = why else usage = Loaded.Failed(why)
            }
            busy = false
        }
    }
}

@Composable
fun usageModel(container: AppContainer, sampling: Boolean): UsageModel =
    viewModel(key = "usage $sampling") { UsageModel({ container.usage }, container.words) }
