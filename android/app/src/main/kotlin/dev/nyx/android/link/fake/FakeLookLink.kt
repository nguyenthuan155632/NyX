package dev.nyx.android.link.fake

import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.LookTarget.Kind
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.with
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * What there is to look at on a Mac that is not there: a page that loads and shows where it was tapped, the windows
 * and a screen with that page in them, and a screen that may not be recorded.
 */
class FakeLookLink(
    scope: CoroutineScope,
    private val link: NyxLink,
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val nowMs: () -> Long = System::currentTimeMillis,
) : LookLink {
    private val page = MutableStateFlow(FakePage(loadedAt = nowMs()))

    private val _notes = MutableStateFlow(FakeNotes.first(nowMs()))
    override val notes: StateFlow<List<PhoneNote>> = _notes.asStateFlow()

    init {
        scope.launch {
            delay(NOTE_MS)
            _notes.update { it.with(FakeNotes.later(nowMs())) }
        }
    }

    override suspend fun targets(): Result<List<LookOffer>> {
        delay(ANSWER_MS)
        if (!link.state.value.isUp) return Result.failure(IllegalStateException(LOST))
        val windows = link.workspace.value?.windows.orEmpty()
        val panes = windows.flatMap { it.tabs }.flatMap { it.panes }
        return Result.success(
            panes.filter { it.kind == Pane.Kind.Web }.map { LookOffer(LookTarget(Kind.Pane, it.id), it.name, isWeb = true, address = "http://localhost:5173/checkout?step=2") } +
                windows.map { window -> LookOffer(LookTarget(Kind.Window, window.id), window.tabs.joinToString { it.title }) } +
                LookOffer(LookTarget(Kind.Screen, SCREEN), "Built-in display", width = 3024, height = 1964) +
                LookOffer(LookTarget(Kind.Screen, CLOSED_SCREEN), "Studio Display", width = 5120, height = 2880),
        )
    }

    override suspend fun shot(target: LookTarget, maxSide: Int): Result<LookShot> {
        delay(ANSWER_MS)
        if (!link.state.value.isUp) return Result.failure(IllegalStateException(LOST))
        return if (target.isClosed) Result.failure(IllegalStateException(NOT_ALLOWED)) else Result.success(take(target, maxSide))
    }

    override fun watch(target: LookTarget, maxSide: Int, everyMs: Long): Flow<LookNews> = flow {
        var last: Any? = null
        delay(ANSWER_MS)
        while (true) {
            val seen: Any = when {
                !link.state.value.isUp -> LookNews.Lost
                target.isClosed -> LookNews.Refused(NOT_ALLOWED)
                else -> scene(target)
            }
            if (seen != last) emit(seen as? LookNews ?: LookNews.Shot(take(target, maxSide)))
            last = seen
            // What is done to the page shows at once.
            val before = page.value
            withTimeoutOrNull(everyMs) { page.first { it != before } }
        }
    }.conflate()

    override fun again(target: LookTarget) = Unit

    override suspend fun act(target: LookTarget, act: LookAct): Result<Unit> {
        delay(ANSWER_MS / 2)
        return when {
            !link.state.value.isUp -> Result.failure(IllegalStateException(LOST))
            target.kind != Kind.Pane -> Result.failure(IllegalStateException("A window can only be looked at."))
            else -> Result.success(page.update { it.after(act, nowMs()) })
        }
    }

    override suspend fun notePicture(note: Long, maxSide: Int): Loaded<PictureData> {
        delay(ANSWER_MS)
        val size = notes.value.find { it.id == note }?.picture ?: return Loaded.Failed("The Mac doesn’t have this picture any more.")
        return Loaded.Ready(FakePictures.read(PictureRef("$note", width = size.width, height = size.height), maxSide))
    }

    override suspend fun clearNotes(): Result<Unit> {
        delay(ANSWER_MS)
        _notes.value = emptyList()
        return Result.success(Unit)
    }

    private val LookTarget.isClosed get() = kind == Kind.Screen && id == CLOSED_SCREEN

    /** What makes two pictures differ. */
    private fun scene(target: LookTarget) = Triple(page.value, page.value.loaded(nowMs()), if (target.kind == Kind.Pane) 0 else step())

    private fun step() = (nowMs() / LOG_MS % 14).toInt()

    private suspend fun take(target: LookTarget, maxSide: Int): LookShot = withContext(work) {
        val page = page.value
        val loaded = page.loaded(nowMs())
        val bitmap = when (target.kind) {
            Kind.Pane -> drawn(FakePage.WIDTH, FakePage.HEIGHT, maxSide) { shop(page, loaded) }
            Kind.Window -> drawn(2400, 1500, maxSide) { window(2400f, 1500f, step(), page, loaded) }
            Kind.Screen -> drawn(3024, 1964, maxSide) { desktop(3024f, 1964f, step(), page, loaded) }
        }
        LookShot(bitmap.encoded(), bitmap.width, bitmap.height)
    }

    companion object {
        const val SCREEN = 1L

        /** One the Mac takes no picture of. */
        const val CLOSED_SCREEN = 2L
        const val NOT_ALLOWED = "NyX needs Screen Recording permission on this Mac."
        private const val LOST = "The connection was lost."

        const val ANSWER_MS = 250L

        /** When one more note comes. */
        const val NOTE_MS = 20_000L
        private const val LOG_MS = 1_500L
    }
}
