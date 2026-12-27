package dev.nyx.android.voice

import dev.nyx.android.voice.Recognisers.Place
import dev.nyx.android.voice.SpeechState.Phase
import dev.nyx.android.voice.SpeechState.Why
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * Listens for as long as the person wants. The recognisers of phones stop after each pause, so this starts them
 * again and puts the pieces together. It stops when it is told to, after a long silence, and when a recogniser fails
 * several times in a row. [scope] runs one thing at a time, and everything here is called there.
 */
class Dictation(
    private val recognisers: Recognisers,
    private val scope: CoroutineScope,
    /** In milliseconds, from any moment on. */
    private val now: () -> Long,
) : SpeechInput {
    private val _state = MutableStateFlow(SpeechState(Phase.NothingHeard))
    override val state: StateFlow<SpeechState> = _state.asStateFlow()

    private var language = ""

    /** What is final. */
    private var settled = ""

    /** What is being said now. */
    private var partial = ""

    private var recogniser: Recogniser? = null
    private var place: Place? = null

    /** The recognisers that do not know the [language]. */
    private val foreign = mutableSetOf<Place>()

    /** One start of a recogniser. An older one may still have something to say, which counts no more. */
    private var go: Go? = null

    /** How often in a row it did not work. */
    private var troubles = 0
    private var next: Job? = null
    private var quiet: Job? = null
    private var ending: Job? = null

    override fun start(language: String, keep: Boolean) {
        release()
        settle(partial)
        if (!keep) settled = ""
        this.language = language
        foreign.clear()
        troubles = 0
        _state.value = SpeechState(text = settled)
        waitForWords()
        listen(again = false)
    }

    override fun finish() {
        if (!_state.value.isOpen || ending != null) return
        val current = recogniser
        // Between two pieces nothing is on its way.
        if (current == null || go == null || next?.isActive == true) return stop()
        _state.update { it.copy(phase = Phase.Ending) }
        ending = scope.launch {
            delay(LAST_WORDS_MS)
            stop()
        }
        current.finish()
    }

    override fun stop() = end(null)

    private fun listen(again: Boolean) {
        val places = recognisers.all()
        if (places.isEmpty()) return end(null, Phase.Missing)
        val best = places.firstOrNull { it !in foreign } ?: return end(Why.Language)
        if (best != place) close()
        val open = recogniser ?: recognisers.open(best) ?: return trouble(Why.Broken)
        recogniser = open
        place = best
        val new = Go(now())
        go = new
        open.start(language, again, new)
    }

    private inner class Go(private val since: Long) : Hearing {
        private var pieces = false
        private var words = false

        private fun mine(what: () -> Unit) {
            if (go === this) what()
        }

        override fun ready() = mine {
            _state.update { if (it.phase == Phase.Starting) it.copy(phase = Phase.Listening) else it }
        }

        override fun louder(level: Float) = mine { _state.update { it.louder(level) } }

        override fun partial(text: String) = mine {
            if (text.isBlank()) return@mine
            heard()
            partial = text.trim()
            show()
        }

        override fun piece(text: String) = mine {
            if (text.isNotBlank()) heard()
            pieces = true
            settle(text.ifBlank { partial })
        }

        override fun ended(text: String?) = mine {
            if (!text.isNullOrBlank()) heard()
            // After pieces some say all of them once more.
            settle(if (pieces) partial else text?.ifBlank { null } ?: partial)
            over()
        }

        override fun failed(fault: Fault) = mine {
            settle(partial)
            when {
                ending != null -> stop()
                fault == Fault.Silence -> over()
                fault == Fault.NotAllowed -> end(Why.NotAllowed)
                fault == Fault.Language -> {
                    place?.let(foreign::add)
                    close()
                    listen(again = false)
                }
                else -> trouble(
                    when (fault) {
                        Fault.Network -> Why.Network
                        Fault.Busy -> Why.Busy
                        else -> Why.Broken
                    },
                )
            }
        }

        private fun heard() {
            words = true
            troubles = 0
            waitForWords()
        }

        private fun over() {
            if (ending != null) return stop()
            // One that gives up at once, again and again, does not listen at all.
            if (!words && now() - since < AT_ONCE_MS) return trouble(Why.Broken)
            if (!words) troubles = 0
            go = null
            next = scope.launch {
                delay(GAP_MS)
                listen(again = true)
            }
        }
    }

    /** Tries it again with a new recogniser, a little later each time, and gives up in the end. */
    private fun trouble(why: Why) {
        close()
        if (++troubles >= MOST_TROUBLES) return end(why)
        next = scope.launch {
            delay(AFTER_TROUBLE_MS * troubles)
            listen(again = true)
        }
    }

    /** It ends by itself once nothing was said for long: it may lie forgotten on a table. */
    private fun waitForWords() {
        quiet?.cancel()
        quiet = scope.launch {
            delay(QUIET_MS)
            end(Why.Quiet)
        }
    }

    private fun end(why: Why?, phase: Phase? = null) {
        if (!_state.value.isOpen) return release()
        settle(partial)
        release()
        _state.update {
            val ended = phase ?: when {
                settled.isNotEmpty() -> Phase.Heard
                why == null || why == Why.Quiet -> Phase.NothingHeard
                else -> Phase.Failed
            }
            it.copy(phase = ended, text = settled, why = why, levels = emptyList())
        }
    }

    private fun settle(text: String) {
        partial = ""
        if (text.isNotBlank()) settled = listOf(settled, text.trim()).filter { it.isNotEmpty() }.joinToString(" ")
        show()
    }

    private fun show() = _state.update { it.copy(text = listOf(settled, partial).filter { part -> part.isNotEmpty() }.joinToString(" ")) }

    private fun close() {
        go = null
        recogniser?.close()
        recogniser = null
        place = null
    }

    private fun release() {
        // The last, as one of them may be what runs now.
        close()
        val jobs = listOf(next, quiet, ending)
        next = null
        quiet = null
        ending = null
        jobs.forEach { it?.cancel() }
    }

    companion object {
        /** Without a word. */
        const val QUIET_MS = 2 * 60_000L

        /** A recogniser asked again within its own answer says that it is busy. */
        const val GAP_MS = 50L

        /** Nobody finds out in this time that nothing was said. */
        const val AT_ONCE_MS = 400L
        const val AFTER_TROUBLE_MS = 500L
        const val MOST_TROUBLES = 4
        const val LAST_WORDS_MS = 1_500L
    }
}
