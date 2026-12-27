package dev.nyx.android.attach

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.UploadLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch

/** One picture at a time on its way into the terminal of [pane], where its path is pasted. */
@Stable
class Pasting(
    private val pane: Long,
    private val scope: CoroutineScope,
    val pictures: Attachments,
    private val uploads: () -> UploadLink,
) {
    var problem by mutableStateOf<Problem?>(null)
        private set
    private var job: Job? = null
    private val _pasted = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /** Each time a path is in the terminal. Nobody hears it later. */
    val pasted: Flow<Unit> = _pasted

    /** In the place of one that is still on its way. */
    fun send(source: PictureSource) {
        cancel()
        pictures.add(listOf(source))
        job = scope.launch { paste() }
    }

    fun again() {
        problem = null
        pictures.again()
        job?.cancel()
        job = scope.launch { paste() }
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
            val failure = uploads().paste(pane, file).exceptionOrNull()
            if (failure == null) {
                pictures.clear()
                _pasted.tryEmit(Unit)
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
}
