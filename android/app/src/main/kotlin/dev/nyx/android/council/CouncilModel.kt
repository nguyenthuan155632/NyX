package dev.nyx.android.council

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.CouncilOutcome
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement

/** One Council for any of its pages, and what is done to it there. One thing is done at a time. */
class CouncilModel(
    val council: String,
    /** Null for the main one. */
    val branch: String?,
    private val link: CouncilLink,
    private val seen: CouncilSeen,
    /** In milliseconds since 1970. */
    private val now: () -> Long = System::currentTimeMillis,
) : ViewModel() {
    val view: StateFlow<Loaded<CouncilView>> = link.council(council, branch)
    val taps: StateFlow<List<CouncilTap>> = link.taps.map { it.here() }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), link.taps.value.here())

    private fun List<CouncilTap>.here() = filter { it.council == council && it.branch == branch }

    /** What is on its way, by its name. */
    var busy by mutableStateOf<JsonElement?>(null)
        private set

    /** What came of the last act, when that has to be said. */
    var said by mutableStateOf<String?>(null)
        private set

    /** How it was when it was looked at before this page was opened. */
    val before: CouncilSeen.Look? = seen.last(council, branch)

    fun looked(view: CouncilView) = seen.looked(view, now())

    /** [then] is called when it was done, and [kept] when nobody knows: it stands among the taps then. */
    fun act(what: JsonElement, kept: () -> Unit = {}, then: (CouncilOutcome.Done) -> Unit = {}) = carry(what, kept, then) { link.act(council, branch, what) }

    fun again(tap: CouncilTap) = carry(tap.what) { link.again(tap.op) }

    fun letGo(tap: CouncilTap) {
        viewModelScope.launch { link.letGo(tap.op) }
    }

    fun hush() {
        said = null
    }

    private fun carry(what: JsonElement, kept: () -> Unit = {}, then: (CouncilOutcome.Done) -> Unit = {}, send: suspend () -> CouncilOutcome) {
        if (busy != null) return
        busy = what
        said = null
        viewModelScope.launch {
            try {
                when (val outcome = send()) {
                    is CouncilOutcome.Done -> then(outcome)
                    is CouncilOutcome.Refused -> said = outcome.say
                    is CouncilOutcome.NotSent -> said = outcome.why
                    is CouncilOutcome.Unheard -> kept()
                }
            } finally {
                busy = null
            }
        }
    }
}
