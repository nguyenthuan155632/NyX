package dev.nyx.android.attach

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.R
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.MOST_PICTURES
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

    /** Puts [more] below what is there. What the system kept is still to come back, above it. */
    fun add(more: String) {
        written = if (written.isBlank()) more else "$written\n$more"
    }

    /** The [kept] text is back. */
    fun restore(kept: String) {
        val added = written
        text = kept
        if (added.isNotBlank()) add(added)
    }

    /** Nothing is to come back any more. */
    fun restored() {
        touched = true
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

    /** What was said and is not in the conversation of the Mac yet. */
    val echoes = Echoes()

    /** The one that waits for its pictures and files, or that the Mac is just giving to the agent. */
    private var going by mutableStateOf<String?>(null)

    /** Whether the picture or file with this [id] is with a text that was sent, and not with the one that is written now. */
    fun isWithEcho(id: Long): Boolean = echoes.all.any { echo -> echo.attached.any { it.id == id } }

    /** What goes with the text that is written now. */
    val free: List<Attached> get() = pictures.all.value.filter { !isWithEcho(it.id) }

    /** How many more can go with it. What stands in the conversation takes no room here. */
    val room: Int get() = (MOST_PICTURES - free.size).coerceAtLeast(0)

    /** With [asked] they were asked for before the system ended the app, by who does not know yet that others are [gone]. */
    fun add(sources: List<Source>, asked: Boolean = false) {
        if (stage != Stage.Handing) problem = null
        used = true
        if (!asked) gone = false
        tooMany = !pictures.add(sources, room)
    }

    /** Another app gave them, and the page was not open to show it. */
    var brought by mutableStateOf(false)
        private set

    fun bring(sources: List<Source>) {
        add(sources)
        brought = true
    }

    /** The page shows them. */
    fun seen() {
        brought = false
    }

    /** The Mac is to tell the new agent in this pane [text] first. It stands in the conversation until it is there, or is not. */
    fun begins(text: String) {
        val echo = echoes.add(text, state = Echo.State.First)
        scope.launch {
            delay(FIRST_MS)
            echoes.giveUp(echo, words.text(if (text.startsWith("/")) R.string.agent_first_unseen else R.string.agent_first_missed))
        }
    }

    /** The conversation of the Mac has these: nothing of them is kept here. */
    fun told(echoes: List<Echo>) = echoes.forEach { echo -> echo.attached.forEach { pictures.remove(it.id) } }

    /** The same, and what the Mac took a while ago and says nothing of: see [Echoes.settle]. */
    fun settle(items: List<AgentItem>, idle: Boolean, long: Boolean = false) = told(echoes.settle(items, idle, long, words.text(R.string.agent_echo_missed)))

    /** Puts a text that may not have been sent back into the field, with its pictures and files. Only a tap does. */
    fun takeBack(id: String) {
        val echo = echoes[id]?.takeIf { it.state is Echo.State.Unsure } ?: return
        echoes.remove(id)
        putBefore(echo.text)
    }

    private fun putBefore(text: String) {
        draft.text = listOf(text, draft.text).filter { it.isNotBlank() }.joinToString("\n")
    }

    /**
     * A reply without files came back. It goes above what was written since, and its [echo] goes. One for an earlier run of
     * NyX is put aside, as somebody else may be in the pane now. One that may have arrived stays where it stands in the
     * conversation, and says so.
     */
    fun giveBack(unsent: Unsent, echo: String? = null) {
        val now = written
        if (echo != null) {
            // It did arrive.
            if (echoes[echo] == null && unsent.unsure != null) return
            if (unsent.unsure != null && (unsent.run == null || now == null || unsent.run == now)) {
                return echoes.change(echo, Echo.State.Unsure(unsent.unsure))
            }
            echoes.remove(echo)
        }
        if (unsent.run != null && now != null && unsent.run != now) return putAside(unsent.text)
        putBefore(unsent.text)
        unsent.unsure?.let(::doubt)
    }

    /**
     * An answer that was typed on a notification of the [run] of NyX and did not arrive goes below what is written. That of an
     * earlier run is put aside, as in [giveBack]. [unsure] says that it may have arrived.
     */
    fun keep(text: String, run: String?, unsure: String?) {
        // Which one is there now is not known yet, and is told by [runs].
        if (written == null) written = run
        if (run != null && run != written) return putAside(text)
        draft.add(text)
        unsure?.let(::doubt)
    }

    private fun putAside(text: String) {
        left = Left(listOfNotNull(left?.text?.ifEmpty { null }, text).joinToString("\n"), left?.files == true)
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
        val left = pictures.all.value.map { it.id }
        if (going?.let(echoes::get)?.attached?.any { it.id !in left } == true || left.isEmpty() || stage == Stage.AfterAnswer && free.isEmpty()) stop()
    }

    fun again() {
        problem = null
        pictures.again()
    }

    /** Sends the draft with the pictures. [asks] is what the page knows of the agent. */
    fun send(asks: Boolean) {
        if (stage != Stage.Writing || free.isEmpty()) return
        problem = null
        if (asks) return refuse(words.text(R.string.attach_asks_now), Why.Asks)
        meant = run.value.number
        pack()?.let { return refuse(it.message.orEmpty(), it.why) }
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
                val refusal = pack() ?: hand() ?: return@launch
                if (refusal.why != Why.Asks) return@launch refuse(refusal.message.orEmpty(), refusal.why)
                unpack()
                stage = Stage.AfterAnswer
            }
        }
    }

    /** Back to writing, unless the Mac has it already. */
    fun stop() {
        if (stage == Stage.Handing) return
        job?.cancel()
        unpack()
        stage = Stage.Writing
    }

    /** What is written stands in the conversation from now on, and the field is empty. */
    private fun pack(): NotTaken? {
        val text = draft.text.trim()
        // The agent would run what is first in its menu.
        if (text == "/") return NotTaken(Why.Other, words.text(R.string.attach_slash_alone))
        // Those of a text that came back are here too.
        if (free.size > MOST_PICTURES) return NotTaken(Why.Other, words.text(R.string.attach_too_many))
        going = echoes.add(text, free, Echo.State.Waiting)
        draft.text = ""
        return null
    }

    /** It did not go, and is back in the field. */
    private fun unpack() {
        val echo = going?.let(echoes::get)
        going = null
        if (echo == null) return
        echoes.remove(echo.id)
        putBefore(echo.text)
    }

    /** The Mac calls its run [word]. After another one the pictures and files go, and the text is put aside. */
    fun runs(word: String) {
        val before = written
        written = word
        if (before == null || before == word) return
        unpack()
        // What is on its way comes back by itself.
        val unsure = echoes.all.filter { it.state is Echo.State.Unsure || it.state == Echo.State.First }
        unsure.asReversed().forEach { putBefore(it.text) }
        val sending = echoes.all.filter { it.state == Echo.State.Sending }.map { it.id }
        val text = draft.text.trim()
        val files = pictures.all.value.isNotEmpty() || gone
        val earlier = left
        drop { it.id !in sending }
        val texts = listOfNotNull(earlier?.text?.ifEmpty { null }, text.ifEmpty { null })
        if (texts.isNotEmpty() || files || earlier != null) left = Left(texts.joinToString("\n"), files || earlier?.files == true)
    }

    /**
     * What the system kept of it while the app was gone: the [text] in the field, and what was [said] and not told yet. It
     * keeps no [files], only that there were some.
     */
    fun restore(text: String, word: String?, aside: String, files: Boolean = false, said: List<Kept> = emptyList()) {
        val now = written
        if (files && aside.isEmpty() && !used && !draft.touched) gone = true
        if (!draft.touched && (text.isNotEmpty() || said.isNotEmpty())) {
            echoes.again(said, words.text(R.string.agent_echo_closed))
            draft.restore(text)
            written = word ?: now
            if (now != null) runs(now)
        }
        // What was added is kept with the page from here on, and would come back twice.
        if (draft.text.isNotEmpty()) draft.restored()
        if (left == null && aside.isNotEmpty()) left = Left(aside, files)
    }

    /** Puts the text that was left back into the field. */
    fun takeLeft() {
        val text = left?.text.orEmpty()
        left = null
        if (text.isNotEmpty()) draft.text = if (draft.text.isBlank()) text else "$text\n${draft.text}"
    }

    fun forget() {
        drop { true }
        echoes.clear()
    }

    private fun drop(echo: (Echo) -> Boolean) {
        job?.cancel()
        going = null
        echoes.all.filter(echo).forEach { echoes.remove(it.id) }
        stage = Stage.Writing
        problem = null
        left = null
        gone = false
        tooMany = false
        draft.text = ""
        pictures.clear()
    }

    /** Null when that was all: it arrived, or may have, or one of the files failed and says so itself. */
    private suspend fun hand(): NotTaken? {
        val id = going ?: return null
        val mine = echoes[id]?.attached.orEmpty().map { it.id }.toSet()
        var forgotten = false
        while (true) {
            stage = Stage.Uploading
            val files = pictures.files(mine)
            if (files.isNullOrEmpty()) {
                unpack()
                stage = Stage.Writing
                return null
            }
            if (!run.isStill(meant)) return NotTaken(Why.Other, words.text(R.string.attach_other_agent))
            stage = Stage.Handing
            echoes.show(id, pictures.all.value.filter { it.id in mine })
            echoes.change(id, Echo.State.Sending)
            val text = echoes[id]?.text.orEmpty()
            val failure = uploads().reply(pane, text, files.values.toList()).exceptionOrNull()
            if (failure == null) {
                echoes.change(id, Echo.State.Sent)
                files.keys.forEach(pictures::remove)
                tooMany = false
                going = null
                stage = Stage.Writing
                return null
            }
            val refusal = failure as? NotTaken ?: NotTaken(Why.Other, failure.message.orEmpty())
            if (refusal.why == Why.MayBeThere) {
                echoes.change(id, Echo.State.Unsure(refusal.message.orEmpty()))
                going = null
                stage = Stage.Writing
                return null
            }
            if (refusal.why != Why.Gone || forgotten) return refusal
            forgotten = true
            echoes.change(id, Echo.State.Waiting)
            pictures.lost()
        }
    }

    private fun refuse(message: String, why: Why) {
        unpack()
        stage = Stage.Writing
        problem = Problem(message, why)
    }

    companion object {
        const val SETTLES_MS = 1_000L

        /** The Mac waits two minutes for the agent, and what it typed takes a moment to be told. */
        const val FIRST_MS = 135_000L
    }
}
