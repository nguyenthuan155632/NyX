package dev.nyx.android.look

import androidx.compose.ui.geometry.Offset
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.agent.pictures.decode
import dev.nyx.android.diff.joined
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.Untyped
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
import kotlinx.coroutines.withTimeoutOrNull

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
    private var checking: Job? = null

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

    /**
     * One picture now, whatever else comes, and a word about what came of it: mostly nothing has changed. After a no
     * it is also watched again. What fails leaves the picture that is there.
     */
    fun refresh() {
        resume()
        if (_state.value.refused != null) link.again(target)
        if (checking?.isActive == true) return
        asking?.cancel()
        val before = _state.value.file
        _state.update { it.copy(check = Check.Asking, notDone = null, loading = false) }
        checking = viewModelScope.launch {
            val mark = launch { delay(MARK_MS) }
            val read = withTimeoutOrNull(CHECK_MS) { link.shot(target, side) }
            val shot = read?.getOrNull()
            // The Mac makes the same file of what looks the same.
            val same = shot != null && before != null && before.bytes.contentEquals(shot.picture.bytes)
            if (shot != null) if (same) _state.update { it.copy(refused = null, lost = false) } else show(shot)
            mark.join()
            when {
                shot == null -> failed(read?.exceptionOrNull()?.message)
                same -> _state.update { it.copy(check = Check.Same(now())) }
                else -> _state.update { it.copy(check = Check.Changed(now())) }
            }
        }
    }

    /** Without [why] there was no answer in time. */
    private fun failed(why: String?) = _state.update {
        val refused = if (it.picture == null) why ?: it.refused else it.refused
        it.copy(check = Check.Failed(now(), why), refused = refused, loading = false)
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
                    val own = (error as? Untyped)?.rest ?: (act as? LookAct.Text)?.text
                    val texts = listOfNotNull(own) + acts.filterIsInstance<LookAct.Text>().map { it.text }
                    acts.clear()
                    _state.update { it.copy(notDone = error.message, loading = false, untyped = (listOfNotNull(it.untyped) + texts).reduceOrNull(::joined)) }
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
        checking?.cancel()
        _state.update { LookState(untyped = it.untyped) }
    }

    /** It is in the field again. */
    fun takeUntyped() = _state.update { it.copy(untyped = null) }

    fun forgetNotDone() = _state.update { it.copy(notDone = null, check = it.check.takeUnless { check -> check is Check.Failed }) }

    companion object {
        const val PAUSE_MS = 5 * 60_000L
        const val PAGE_SIDE = 1_600
        const val SCREEN_SIDE = 2_048

        /** What a page takes to show what was done to it. */
        const val ACTED_MS = 500L

        /** How long somebody waits for a picture they asked for. */
        const val CHECK_MS = 12_000L

        /** The least that the sign of it is seen. */
        const val MARK_MS = 400L
        private const val NOTHING_MS = 3_000L
        private const val SCROLL_MS = 80L
    }
}
