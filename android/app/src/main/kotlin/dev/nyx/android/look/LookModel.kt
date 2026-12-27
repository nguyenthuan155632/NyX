package dev.nyx.android.look

import androidx.compose.ui.geometry.Offset
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.agent.pictures.decode
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Looks at one [target], and passes on what is done to it. Everything here runs on the main thread. */
class LookModel(
    private val link: LookLink,
    private val target: LookTarget,
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val now: () -> Long = System::currentTimeMillis,
) : ViewModel() {
    private val _state = MutableStateFlow(LookState())
    val state: StateFlow<LookState> = _state.asStateFlow()

    /** Counts the touches. Every one puts the pause off. */
    private val touches = MutableStateFlow(0)
    private val awake = MutableStateFlow(true)

    private var everyMs: Long? = null
    private var asking: Job? = null

    private val acts = ArrayDeque<LookAct>()
    private val more = Channel<Unit>(Channel.CONFLATED)

    /** As sharp as the text on it needs: a screen holds more of it than a page. */
    private val side = if (target.kind == LookTarget.Kind.Pane) PAGE_SIDE else SCREEN_SIDE

    init {
        viewModelScope.launch { for (signal in more) carryOut() }
    }

    /**
     * Looks for as long as this runs: while the picture is on the screen. With [everyMs] pictures come by
     * themselves until nobody has touched the phone for [PAUSE_MS]; without it only when they are asked for.
     */
    suspend fun look(everyMs: Long?) {
        this.everyMs = everyMs
        awake.value = true
        try {
            awake.collectLatest { awake ->
                _state.update { it.copy(paused = !awake, live = awake && everyMs != null, loading = awake) }
                when {
                    !awake -> Unit
                    everyMs == null -> ask()
                    else -> coroutineScope {
                        launch { pauseWhenLeft() }
                        link.watch(target, side, everyMs).collect(::hear)
                    }
                }
            }
        } finally {
            _state.update { it.copy(live = false, loading = false) }
        }
    }

    private suspend fun pauseWhenLeft() = touches.collectLatest {
        delay(PAUSE_MS)
        awake.value = false
    }

    /** Somebody is there. */
    fun touched() {
        touches.value++
    }

    fun resume() {
        touched()
        awake.value = true
    }

    /** One picture now, whatever else comes. After a no it is also watched again. */
    fun refresh() {
        touched()
        if (_state.value.refused != null) link.again(target)
        if (asking?.isActive == true) return
        ask()
    }

    private fun ask(afterMs: Long = 0) {
        asking?.cancel()
        _state.update { it.copy(loading = true) }
        asking = viewModelScope.launch {
            delay(afterMs)
            link.shot(target, side).fold({ show(it) }, { error -> refuse(error.message.orEmpty()) })
        }
    }

    private suspend fun hear(news: LookNews) = when (news) {
        LookNews.Waiting -> _state.update { it.copy(loading = true) }
        LookNews.Lost -> _state.update { it.copy(lost = true, loading = false) }
        is LookNews.Refused -> refuse(news.message)
        is LookNews.Shot -> show(news.shot)
    }

    private fun refuse(message: String) = _state.update { it.copy(refused = message, lost = false, loading = false) }

    private suspend fun show(shot: LookShot) {
        val picture = withContext(work) { decode(shot.picture.bytes, side) }
        _state.update {
            if (picture == null) {
                it.copy(loading = false)
            } else {
                it.copy(picture = picture, file = shot.picture, at = now(), loading = false, refused = null, lost = false)
            }
        }
    }

    /** [place] is a part of the picture, see [LookAct]. */
    fun tap(place: Offset) = act(LookAct.Tap(place.x, place.y))

    fun act(act: LookAct) {
        touched()
        val last = acts.lastOrNull()
        // What a finger does while the last of it is on its way goes together.
        if (act is LookAct.Scroll && last is LookAct.Scroll) {
            acts[acts.lastIndex] = LookAct.Scroll(last.dx + act.dx, last.dy + act.dy)
        } else {
            acts += act
        }
        more.trySend(Unit)
    }

    private suspend fun carryOut() {
        while (true) {
            val act = acts.removeFirstOrNull() ?: return
            _state.update { it.copy(loading = true) }
            link.act(target, act).fold(
                {
                    _state.update { it.copy(notDone = null) }
                    seeWhatCame()
                },
                { error ->
                    // What was meant to come after it makes no sense without it.
                    acts.clear()
                    _state.update { it.copy(notDone = error.message, loading = false) }
                },
            )
            if (act is LookAct.Scroll) delay(SCROLL_MS)
        }
    }

    /** The page may look the same as before, and then nothing comes by itself. */
    private fun seeWhatCame() {
        if (everyMs == null || _state.value.refused != null) ask(ACTED_MS) else {
            asking?.cancel()
            asking = viewModelScope.launch {
                delay(NOTHING_MS)
                _state.update { it.copy(loading = false) }
            }
        }
    }

    /** Nobody sees it any more. */
    fun forgetPicture() {
        asking?.cancel()
        _state.value = LookState()
    }

    fun forgetNotDone() = _state.update { it.copy(notDone = null) }

    companion object {
        const val PAUSE_MS = 5 * 60_000L
        const val PAGE_SIDE = 1_600
        const val SCREEN_SIDE = 2_048

        /** What a page takes to show what was done to it. */
        const val ACTED_MS = 500L
        private const val NOTHING_MS = 3_000L
        private const val SCROLL_MS = 80L
    }
}
