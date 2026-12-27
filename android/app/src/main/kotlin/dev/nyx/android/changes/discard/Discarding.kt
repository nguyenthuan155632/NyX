package dev.nyx.android.changes.discard

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.changes.FileGroups
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.GitDiscarded
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.Unheard
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** What was discarded last, until something else is done. */
data class LastDiscard(val repo: String, val done: GitDiscarded)

/** Why the Mac did not discard, or did not put back when it was to [undo]. When it is [unheard] it may have done it. */
data class Trouble(val message: String, val undo: Boolean, val unheard: Boolean)

/**
 * Discarding changes: first the person is asked, and only their yes sends anything. Nothing is sent a second time by
 * itself. [groups] are the files of the repository that is shown.
 */
@Stable
class Discarding(private val link: GitLink, private val scope: CoroutineScope, private val repo: () -> String?, private val groups: () -> FileGroups) {
    /** The paths that are asked about, and whether they are all there are. */
    private var asked by mutableStateOf<Asked?>(null)

    private data class Asked(val paths: Set<String>, val all: Boolean)

    /** The question for the person. It follows the files: what cannot be discarded any more is not in it. */
    val question: Question?
        get() {
            val asked = asked ?: return null
            val unstaged = groups().unstaged
            val files = unstaged.filter { it.path in asked.paths && it.discard != null }
            if (files.isEmpty()) return null
            val staged = groups().staged.mapTo(mutableSetOf()) { it.path }
            return Question(files, staged, left = if (asked.all) unstaged.count { it.discard == null } else 0)
        }

    var last by mutableStateOf<LastDiscard?>(null)
        private set

    /** The notice with the way back was not there long enough yet. */
    var told by mutableStateOf(true)
        private set
    var trouble by mutableStateOf<Trouble?>(null)
        private set

    /** The Mac is at it. */
    var busy by mutableStateOf(false)
        private set

    fun ask(file: ChangedFile) = ask(listOf(file), all = false)

    /** For all that is not staged. The Mac takes no more than [MOST] at once. */
    fun askAll() = ask(groups().discardable, all = true)

    private fun ask(files: List<ChangedFile>, all: Boolean) {
        if (busy) return
        asked = Asked(files.filter { it.discard != null }.take(MOST).mapTo(mutableSetOf()) { it.path }, all)
    }

    fun leaveIt() {
        asked = null
    }

    /** The person said yes to [question]. What came into the list since is not a part of that. */
    fun discard(question: Question) {
        asked = null
        val repo = repo() ?: return
        if (busy) return
        busy = true
        scope.launch {
            link.discard(repo, question.files.map { it.path })
                .onSuccess {
                    last = LastDiscard(repo, it)
                    told = false
                }
                .onFailure { trouble = Trouble(it.message.orEmpty(), undo = false, unheard = it is Unheard) }
            busy = false
        }
    }

    /** Puts back what was discarded last. [onDone] is called when it is there again. */
    fun undo(onDone: () -> Unit) {
        val what = last ?: return
        if (busy) return
        busy = true
        told = true
        scope.launch {
            link.undoDiscard(what.repo, what.done.undo)
                .onSuccess {
                    if (last == what) last = null
                    onDone()
                }
                .onFailure { trouble = Trouble(it.message.orEmpty(), undo = true, unheard = it is Unheard) }
            busy = false
        }
    }

    fun wasTold() {
        told = true
    }

    fun knowsTrouble() {
        trouble = null
    }

    /** Something else was done, or another place is shown: the way back is no longer offered here. */
    fun forget() {
        asked = null
        last = null
        told = true
    }

    companion object {
        const val MOST = 1_000
    }
}

/** What "Discard all" takes. */
val FileGroups.discardable: List<ChangedFile> get() = unstaged.filter { it.discard != null }
