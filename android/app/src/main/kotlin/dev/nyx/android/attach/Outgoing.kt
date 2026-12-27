package dev.nyx.android.attach

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.R
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.OnlyRun
import dev.nyx.android.link.Run
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.isStill
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** What is being written to an agent. It outlives the page, so that nothing is lost on the way to the terminal and back. */
@Stable
class Draft {
    private var written by mutableStateOf("")

    /** Something was written since the app was started. */
    var touched = false
        private set

    var text: String
        get() = written
        set(value) {
            written = value
            touched = true
        }

    /** Puts [more] below what is there. */
    fun add(more: String) {
        text = if (text.isBlank()) more else "$text\n$more"
    }
}

/** A text that was not sent, or empty, and whether there were [files] with it, which are gone. */
data class Left(val text: String, val files: Boolean)

/** Why what was sent did not get through. */
data class Problem(val message: String, val why: Why)

/**
 * A text with pictures and files on its way to the agent in [pane]. What did not arrive stays here, all of it. [asked] says
 * whether the agent asks something, as an answer has no room for one.
 */
@Stable
class Outgoing(
    private val pane: Long,
    private val scope: CoroutineScope,
    private val words: Words,
    val pictures: Attachments,
    private val uploads: () -> UploadLink,
    private val asked: Flow<Boolean>,
    val draft: Draft = Draft(),
    private val run: StateFlow<Run> = OnlyRun,
) {
    enum class Stage {
        /** Nothing was sent. */
        Writing,

        /** Send was pressed, and they are not all on the Mac yet. */
        Uploading,

        /** The Mac gives it to the agent. It cannot be stopped any more. */
        Handing,

        /** It goes once the agent has its answer. */
        AfterAnswer,
    }

    var stage by mutableStateOf(Stage.Writing)
        private set
    var problem by mutableStateOf<Problem?>(null)
        private set

    /** Some of what was added last was left out for want of room. */
    var tooMany by mutableStateOf(false)
        private set
    private var job: Job? = null

    /** What was left when NyX was started again. Somebody else may be in the pane, so it goes nowhere by itself. */
    var left by mutableStateOf<Left?>(null)
        private set

    /** Pictures or files were here when the system ended the app, and are no more. */
    var gone by mutableStateOf(false)
        private set

    /** Something was added since the app was started. */
    private var used = false

    /** What the Mac calls the run of NyX that all of this was written for. */
    var written: String? = null
        private set

    /** The run of NyX in which it was sent. Another one may have another agent in this pane. */
    private var meant = 0

    fun add(sources: List<Source>) {
        if (stage != Stage.Handing) problem = null
        used = true
        gone = false
        tooMany = !pictures.add(sources)
    }

    /**
     * A reply without files came back. It goes above what was written since. One for an earlier run of NyX is put aside, as
     * somebody else may be in the pane now.
     */
    fun giveBack(unsent: Unsent) {
        val now = written
        if (unsent.run != null && now != null && unsent.run != now) {
            left = Left(listOfNotNull(left?.text?.ifEmpty { null }, unsent.text).joinToString("\n"), left?.files == true)
            return
        }
        draft.text = listOf(unsent.text, draft.text).filter { it.isNotBlank() }.joinToString("\n")
        unsent.unsure?.let(::doubt)
    }

    /** A text without files got no answer, and is back in the field. It may have arrived, as [message] says. */
    fun doubt(message: String) {
        if (stage == Stage.Writing) problem = Problem(message, Why.MayBeThere)
    }

    /** The person sent a text without files, whatever was said of the one before. */
    fun settled() {
        gone = false
        if (stage == Stage.Writing) problem = null
    }

    /** The person read that they are gone. */
    fun knowsGone() {
        gone = false
    }

    fun remove(id: Long) {
        if (stage == Stage.Handing) return
        problem = null
        tooMany = false
        pictures.remove(id)
        if (pictures.all.value.isEmpty()) stop()
    }

    fun again() {
        problem = null
        pictures.again()
    }

    /** Sends the draft with the pictures. [asks] is what the page knows of the agent. */
    fun send(asks: Boolean) {
        if (stage != Stage.Writing || pictures.all.value.isEmpty()) return
        problem = null
        if (asks) return refuse(words.text(R.string.attach_asks_now), Why.Asks)
        meant = run.value.number
        // Whatever kept one of them may be over.
        pictures.again()
        job = scope.launch {
            val refusal = hand() ?: return@launch
            refuse(refusal.message.orEmpty(), refusal.why)
        }
    }

    /** The same, as soon as the agent has the answer to what it asks now. */
    fun sendAfterAnswer() {
        if (stage != Stage.Writing) return
        problem = null
        meant = run.value.number
        stage = Stage.AfterAnswer
        job = scope.launch {
            while (true) {
                asked.first { !it }
                // The answer is on its way itself.
                delay(SETTLES_MS)
                val refusal = hand() ?: return@launch
                if (refusal.why != Why.Asks) return@launch refuse(refusal.message.orEmpty(), refusal.why)
                stage = Stage.AfterAnswer
            }
        }
    }

    /** Back to writing, unless the Mac has it already. */
    fun stop() {
        if (stage == Stage.Handing) return
        job?.cancel()
        stage = Stage.Writing
    }

    /** The Mac calls its run [word]. After another one the pictures and files go, and the text is put aside. */
    fun runs(word: String) {
        val before = written
        written = word
        if (before == null || before == word) return
        val text = draft.text.trim()
        val files = pictures.all.value.isNotEmpty() || gone
        val earlier = left
        forget()
        val texts = listOfNotNull(earlier?.text?.ifEmpty { null }, text.ifEmpty { null })
        if (texts.isNotEmpty() || files || earlier != null) left = Left(texts.joinToString("\n"), files || earlier?.files == true)
    }

    /** What the system kept of it while the app was gone. It keeps no [files], only that there were some. */
    fun restore(text: String, word: String?, aside: String, files: Boolean = false) {
        val now = written
        if (files && aside.isEmpty() && !used && !draft.touched) gone = true
        if (!draft.touched && text.isNotEmpty()) {
            draft.text = text
            written = word ?: now
            if (now != null) runs(now)
        }
        if (left == null && aside.isNotEmpty()) left = Left(aside, files)
    }

    /** Puts the text that was left back into the field. */
    fun takeLeft() {
        val text = left?.text.orEmpty()
        left = null
        if (text.isNotEmpty()) draft.text = if (draft.text.isBlank()) text else "$text\n${draft.text}"
    }

    fun forget() {
        job?.cancel()
        stage = Stage.Writing
        problem = null
        left = null
        gone = false
        tooMany = false
        draft.text = ""
        pictures.clear()
    }

    /** Null when that was all: it arrived, or one of them failed and says so itself. */
    private suspend fun hand(): NotTaken? {
        var forgotten = false
        while (true) {
            stage = Stage.Uploading
            val files = pictures.files()
            if (files.isNullOrEmpty()) {
                stage = Stage.Writing
                return null
            }
            if (!run.isStill(meant)) return NotTaken(Why.Other, words.text(R.string.attach_other_agent))
            val text = draft.text
            // It can be typed until now, and the agent would run what is first in its menu.
            if (text.trim() == "/") return NotTaken(Why.Other, words.text(R.string.attach_slash_alone))
            stage = Stage.Handing
            val failure = uploads().reply(pane, text.trim(), files.values.toList()).exceptionOrNull()
            if (failure == null) {
                // What was added meanwhile is for the next one.
                draft.text = draft.text.removePrefix(text).trimStart()
                files.keys.forEach(pictures::remove)
                tooMany = false
                stage = Stage.Writing
                return null
            }
            val refusal = failure as? NotTaken ?: NotTaken(Why.Other, failure.message.orEmpty())
            if (refusal.why != Why.Gone || forgotten) return refusal
            forgotten = true
            pictures.lost()
        }
    }

    private fun refuse(message: String, why: Why) {
        stage = Stage.Writing
        problem = Problem(message, why)
    }

    companion object {
        const val SETTLES_MS = 1_000L
    }
}
