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
data class LastDiscard(val repo: String, val done: GitDiscarded, val paths: Set<String> = emptySet())

/** Why the Mac did not discard in [repo], or did not put back when it was to [undo]. When it is [unheard] it may have done it. */
data class Trouble(val repo: String, val message: String, val undo: Boolean, val unheard: Boolean)

/**
 * Discarding changes: first the person is asked, and only their yes sends anything. Nothing is sent a second time by
 * itself. [groups] are the files of the repository that is shown.
 */
@Stable
class Discarding(private val link: GitLink, private val scope: CoroutineScope, private val repo: () -> String?, private val groups: () -> FileGroups) {
    /** The paths of [repo] that are asked about, whether all that can be was asked for, and whether that was too much. */
    private var asked by mutableStateOf<Asked?>(null)

    private data class Asked(val repo: String, val paths: Set<String>, val all: Boolean, val tooMany: Boolean)

    /** The question for the person. It follows the files: what cannot be discarded any more is not in it. */
    val question: Question?
        get() {
            val asked = asked?.takeIf { it.repo == repo() } ?: return null
            val unstaged = groups().unstaged
            val files = asked.of(unstaged)
            if (files.isEmpty()) return null
            val staged = groups().staged.mapTo(mutableSetOf()) { it.path }
            return Question(
                asked.repo,
                files,
                staged,
                left = if (asked.all) unstaged.count { it.discard == null } else 0,
                later = if (asked.tooMany) unstaged.count { it.discard != null && it.path !in asked.paths } else 0,
            )
        }

    private fun Asked.of(unstaged: List<ChangedFile>) = unstaged.filter { it.path in paths && it.discard != null }

    var last by mutableStateOf<LastDiscard?>(null)
        private set

    /** The [last] one, when it was to be put back and no word came of it. */
    private var doubted: LastDiscard? = null

    /** The notice with the way back was not there long enough yet. */
    var told by mutableStateOf(true)
        private set
    var trouble by mutableStateOf<Trouble?>(null)
        private set

    /** The Mac is at it: at the discard, or at what takes it back when it is [Work.Undo]. */
    var work by mutableStateOf<Work?>(null)
        private set
    val busy: Boolean get() = work != null

    enum class Work { Discard, Undo }

    fun ask(file: ChangedFile) = ask(listOf(file), all = false)

    /** For all that is not staged. The Mac takes no more than [MOST] at once. */
    fun askAll() = ask(groups().discardable, all = true)

    private fun ask(files: List<ChangedFile>, all: Boolean) {
        // Two rows can be drawn aside at once. What is asked already does not change under a finger.
        if (busy || question != null) return
        val repo = repo() ?: return
        val paths = files.filter { it.discard != null }.map { it.path }
        asked = Asked(repo, paths.take(MOST).toSet(), all, tooMany = paths.size > MOST)
    }

    /** The files are others now. What left them is not asked about again when it comes back: nobody would expect it. */
    fun filesChanged() {
        seeWhatIsBack()
        val asked = asked ?: return
        val paths = asked.of(groups().unstaged).mapTo(mutableSetOf()) { it.path }
        this.asked = asked.copy(paths = paths).takeIf { paths.isNotEmpty() }
    }

    /** All of it stands in the list again, so there is nothing left to put back. */
    private fun seeWhatIsBack() {
        val back = doubted?.takeIf { it == last && it.paths.isNotEmpty() } ?: return
        if (groups().unstaged.mapTo(mutableSetOf()) { it.path }.containsAll(back.paths)) last = null
    }

    fun leaveIt() {
        asked = null
    }

    /**
     * The person said yes to [question]. What came into the list since is not a part of that, and another repository that
     * took the place of this one has nothing to do with it.
     */
    fun discard(question: Question) {
        asked = null
        val repo = question.repo
        if (busy || repo != repo()) return
        work = Work.Discard
        scope.launch {
            link.discard(repo, question.files.map { it.path })
                .onSuccess {
                    last = LastDiscard(repo, it, question.files.mapTo(mutableSetOf()) { file -> file.path })
                    told = false
                }
                .onFailure { trouble = Trouble(repo, it.message.orEmpty(), undo = false, unheard = it is Unheard) }
            work = null
        }
    }

    /** Puts back what was discarded last. [onDone] is called when it is there again. */
    fun undo(onDone: () -> Unit) {
        val what = last ?: return
        if (busy) return
        work = Work.Undo
        told = true
        scope.launch {
            link.undoDiscard(what.repo, what.done.undo)
                .onSuccess {
                    if (last == what) last = null
                    onDone()
                }
                .onFailure {
                    trouble = Trouble(what.repo, it.message.orEmpty(), undo = true, unheard = it is Unheard)
                    if (it is Unheard) doubted = what
                    seeWhatIsBack()
                }
            work = null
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
