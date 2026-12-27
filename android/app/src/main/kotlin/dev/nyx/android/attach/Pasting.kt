package dev.nyx.android.attach

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.OnlyRun
import dev.nyx.android.link.Run
import dev.nyx.android.link.Upload
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.isStill
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** One picture or file at a time on its way into the terminal of [pane], where its path is pasted. */
@Stable
class Pasting(
    private val pane: Long,
    private val scope: CoroutineScope,
    val pictures: Attachments,
    private val run: StateFlow<Run> = OnlyRun,
    private val uploads: () -> UploadLink,
) {
    var problem by mutableStateOf<Problem?>(null)
        private set
    private var job: Job? = null

    /** The run of NyX that was in view. */
    private var meant = 0
    private val _pasted = MutableSharedFlow<Upload.Kind>(extraBufferCapacity = 1)

    /** Each time a path is in the terminal. Nobody hears it later. */
    val pasted: Flow<Upload.Kind> = _pasted

    private var written: String? = null
    private val _dropped = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /** Each time one is given up because NyX was started again. */
    val dropped: Flow<Unit> = _dropped

    /** In the place of one that is still on its way. */
    fun send(source: Source) {
        cancel()
        meant = run.value.number
        pictures.add(listOf(source))
        job = scope.launch { paste() }
    }

    fun again() {
        problem = null
        meant = run.value.number
        pictures.again()
        job?.cancel()
        job = scope.launch { paste() }
    }

    /** NyX was started again: another terminal may have the number of this one. */
    fun runs(word: String) {
        val before = written
        written = word
        if (before == null || before == word || pictures.all.value.isEmpty()) return
        cancel()
        _dropped.tryEmit(Unit)
    }

    fun cancel() {
        job?.cancel()
        problem = null
        pictures.clear()
    }

    private suspend fun paste() {
        var forgotten = false
        while (true) {
            val file = pictures.files()?.values?.firstOrNull() ?: return
            if (!run.isStill(meant)) {
                problem = Problem(RESTARTED, Why.Other)
                return
            }
            val failure = uploads().paste(pane, file).exceptionOrNull()
            if (failure == null) {
                val kind = pictures.all.value.firstOrNull()?.kind ?: Upload.Kind.Picture
                pictures.clear()
                _pasted.tryEmit(kind)
                return
            }
            val why = (failure as? NotTaken)?.why ?: Why.Other
            if (why != Why.Gone || forgotten) {
                problem = Problem(failure.message.orEmpty(), why)
                return
            }
            forgotten = true
            pictures.lost()
        }
    }

    private companion object {
        const val RESTARTED = "NyX was started again on the Mac, so this may be another terminal now. Look first, then try again."
    }
}
