package dev.nyx.android.usage

import android.os.SystemClock
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.AppContainer
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.main.clock
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** How much the agents have used. It is asked for once at a time, as the Mac may take long to answer. */
class UsageModel(
    private val mac: () -> UsageLink,
    private val words: Words,
    /** The Unix time in seconds, by the phone. */
    private val now: () -> Long = ::clock,
    /** Milliseconds that only go on, also when the phone is set to another time. */
    private val ticks: () -> Long = SystemClock::elapsedRealtime,
) : ViewModel() {
    var usage by mutableStateOf<Loaded<Usage>>(Loaded.Loading)
        private set

    /** An answer is on its way. */
    var busy by mutableStateOf(false)
        private set

    /** Why there is nothing newer than [usage], which stays. */
    var refused by mutableStateOf<String?>(null)
        private set

    /** By how many seconds the clock of the Mac is ahead of that of the phone. 0 from a Mac that does not say what it shows. */
    var ahead by mutableLongStateOf(0L)
        private set

    /**
     * A window was over when it arrived, which no Mac sends: one of the clocks is wrong, and nobody knows which. It is
     * shown without that time.
     */
    private var isUnsure by mutableStateOf(false)

    private var asking: Job? = null
    private var askedAt = 0L

    /** What the Mac knows already is good enough. */
    fun read() = ask(fresh = false)

    /** The person wants to see it anew. */
    fun refresh() = ask(fresh = true)

    /** Whether something newer is wanted than what is shown at [now], by the phone. */
    fun isOutdated(now: Long): Boolean = isUnsure || usage.valueOrNull()?.hasOver(now + ahead) == true

    /** Asks for something newer until it is cancelled, each time [AGAIN_MS] after the last question, whoever asked that. */
    suspend fun keepReading() {
        while (true) {
            snapshotFlow { busy }.first { !it }
            delay((askedAt + AGAIN_MS - ticks()).coerceAtLeast(0))
            read()
        }
    }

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
        askedAt = ticks()
        refused = null
        asking = viewModelScope.launch {
            mac().usage(fresh).fold(::show) {
                val why = notDone(it).text(words)
                if (usage is Loaded.Ready) refused = why else usage = Loaded.Failed(why)
            }
            busy = false
        }
    }

    private fun show(told: Usage) {
        val here = now()
        ahead = told.now?.minus(here) ?: 0
        isUnsure = told.now == null && told.hasOver(here)
        usage = Loaded.Ready(if (isUnsure) told.withoutPast(here) else told)
    }

    internal companion object {
        const val AGAIN_MS = 60_000L
    }
}

@Composable
fun usageModel(container: AppContainer, sampling: Boolean): UsageModel =
    viewModel(key = "usage $sampling") { UsageModel({ container.usage }, container.words) }
