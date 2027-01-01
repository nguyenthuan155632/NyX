package dev.nyx.android.home.tabs

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabsLink
import dev.nyx.android.words.Words
import dev.nyx.android.words.notDone
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * The sheet for the name of a [tab] is open, which was called [title] then. Each sheet has a [number] of its own. [run] is what
 * the Mac called its run: in the next one the id is that of another tab.
 */
@Serializable
data class Renaming(val number: Int, val tab: Long, val run: String?, val title: String)

/**
 * Something runs in the [tab], and the person is asked whether to close it. It [changed] when they said yes to something else. The rest
 * is as in [Renaming].
 */
@Serializable
data class Closing(val number: Int, val tab: Long, val run: String?, val title: String, val running: TabClosing.Running, val changed: Boolean = false)

/** Why the Mac did not do what was asked in the sheet with this [number]. */
class Refusal(val number: Int, val why: String)

/**
 * What is asked of the tabs, one thing at a time, and the sheets that ask for it. An answer finds its sheet also after the phone
 * was turned, and the sheets are there again after the system ended the app. [say] is for what has no sheet any more.
 */
class TabsModel(
    private val tabs: () -> TabsLink,
    private val words: Words,
    private val run: () -> String?,
    private val say: (String) -> Unit,
    private val saved: SavedStateHandle,
) : ViewModel() {
    var renaming by mutableStateOf(saved.get<String>(RENAMING)?.let { Json.decodeFromString<Renaming>(it) })
        private set
    var closing by mutableStateOf(saved.get<String>(CLOSING)?.let { Json.decodeFromString<Closing>(it) })
        private set

    /** Something is on its way. Until it is done nothing else is asked for. */
    var busy by mutableStateOf(false)
        private set
    private var refusal by mutableStateOf<Refusal?>(null)

    /** What the sheet with this [number] has to say. */
    fun refused(number: Int): String? = refusal?.takeIf { it.number == number }?.why

    fun beginRename(tab: Tab) = show(Renaming(next(), tab.id, run(), tab.title))

    fun endRename() = show(null as Renaming?)

    fun rename(at: Renaming, name: String) = ask(at.number, { rename(at.tab, name) }) { if (renaming?.number == at.number) endRename() }

    /** It makes its name itself again. */
    fun resetName(tab: Tab) = ask(null, { rename(tab.id, "") }) {}

    /** Asks the person first when something runs in it. */
    fun close(tab: Tab) {
        // In the one that there is by the time of the answer the id may be that of another tab.
        val asked = run()
        ask(null, { close(tab.id, force = false) }) {
            if (it is TabClosing.Running) show(Closing(next(), tab.id, asked, tab.title, it))
        }
    }

    /** The person was asked, and said yes to what was listed. When something else runs by now they are asked again. */
    fun close(at: Closing) = ask(at.number, { close(at.tab, force = true, at.running.listed) }) {
        val open = closing?.number == at.number
        if (it is TabClosing.Running) show(at.copy(number = if (open) at.number else next(), running = it, changed = true)) else if (open) endClose()
    }

    fun endClose() = show(null as Closing?)

    private fun <T> ask(number: Int?, what: suspend TabsLink.() -> Result<T>, done: (T) -> Unit) {
        if (busy) return
        busy = true
        refusal = null
        viewModelScope.launch {
            try {
                tabs().what().fold(done) { refuse(number, notDone(it).text(words)) }
            } finally {
                busy = false
            }
        }
    }

    private fun refuse(number: Int?, why: String) {
        if (number != null && (number == renaming?.number || number == closing?.number)) refusal = Refusal(number, why) else say(why)
    }

    private fun show(sheet: Renaming?) {
        renaming = sheet
        saved[RENAMING] = sheet?.let { Json.encodeToString(it) }
    }

    private fun show(sheet: Closing?) {
        closing = sheet
        saved[CLOSING] = sheet?.let { Json.encodeToString(it) }
    }

    private fun next(): Int = (saved.get<Int>(LAST) ?: 0).plus(1).also { saved[LAST] = it }

    private companion object {
        const val RENAMING = "renaming"
        const val CLOSING = "closing"
        const val LAST = "last sheet"
    }
}
