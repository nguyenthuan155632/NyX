package dev.nyx.android.attach

import androidx.compose.ui.graphics.ImageBitmap
import dev.nyx.android.R
import dev.nyx.android.link.MOST_PICTURES
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.Upload
import dev.nyx.android.link.UploadLink
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** A picture or another file that was picked. Its [thumb], or its [name] and [size] in bytes, are there once it was prepared. */
data class Attached(
    val id: Long,
    val state: State,
    val thumb: ImageBitmap? = null,
    val kind: Upload.Kind = Upload.Kind.Picture,
    val name: String? = null,
    val size: Long? = null,
) {
    sealed interface State {
        data object Preparing : State

        /** It begins once more when the Mac is back. */
        data object Waiting : State

        /** [share] of it is on the Mac, from 0 to 1. */
        data class Sending(val share: Float) : State

        /** The Mac has it and calls it [file]. */
        data class There(val file: String) : State

        /** [why] is null when the file itself is the reason, and trying again is of no use. */
        data class Failed(val message: String, val why: Why?) : State
    }

    val again: Boolean get() = (state as? State.Failed)?.why != null
}

/**
 * The pictures and files that go with one text, or into one terminal. Each is prepared and sent as soon as it is added, so that
 * little is left to wait for later. [scope] runs one thing at a time, and everything here is called there.
 */
class Attachments(
    private val scope: CoroutineScope,
    private val words: Words,
    private val uploads: () -> UploadLink,
    private val online: Flow<Boolean>,
    private val disk: CoroutineDispatcher = Dispatchers.IO,
) {
    private class Work(var made: Prepared? = null, var job: Job? = null)

    private val works = mutableMapOf<Long, Work>()
    private var last = 0L

    private val _all = MutableStateFlow<List<Attached>>(emptyList())
    val all: StateFlow<List<Attached>> = _all.asStateFlow()

    val room: Int get() = MOST_PICTURES - _all.value.size

    /** Whether there was room for all of [sources]. The first ones are taken when not. */
    fun add(sources: List<Source>): Boolean {
        val fits = sources.size <= room
        sources.take(room).forEach(::add)
        return fits
    }

    private fun add(source: Source) {
        val id = ++last
        val work = Work()
        works[id] = work
        _all.update { it + Attached(id, Attached.State.Preparing, kind = source.kind) }
        work.job = scope.launch {
            val made = try {
                source.read()
            } catch (unfit: Unfit) {
                _all.update { all -> all.map { if (it.id == id) it.copy(name = unfit.name) else it } }
                return@launch change(id, Attached.State.Failed(unfit.message.orEmpty(), why = null))
            }
            // It was taken away meanwhile.
            if (works[id] !== work) return@launch drop(made)
            work.made = made
            _all.update { all -> all.map { if (it.id == id) it.copy(thumb = made.thumb, name = made.name, size = made.file.length()) else it } }
            send(id, made)
        }
    }

    fun remove(id: Long) {
        val work = works.remove(id) ?: return
        work.job?.cancel()
        work.made?.let(::drop)
        _all.update { all -> all.filter { it.id != id } }
    }

    fun clear() = works.keys.toList().forEach(::remove)

    /** Sends those once more that failed for a reason that may be gone. */
    fun again() = _all.value.filter { it.again }.forEach { sendAgain(it.id) }

    /** The same for those the Mac had and has no more. */
    fun lost() = _all.value.filter { it.state is Attached.State.There }.forEach { sendAgain(it.id) }

    private fun sendAgain(id: Long) {
        val work = works[id] ?: return
        val made = work.made ?: return
        work.job?.cancel()
        change(id, Attached.State.Sending(0f))
        work.job = scope.launch { send(id, made) }
    }

    /** Waits until the Mac has all of them, or [only] these, and says what it calls each, by its id. Null when one failed. */
    suspend fun files(only: Set<Long>? = null): Map<Long, String>? {
        val done = all.map { all -> all.filter { only == null || it.id in only } }.first { all -> all.all { it.state is Attached.State.There } || all.any { it.state is Attached.State.Failed } }
        return done.associate { it.id to ((it.state as? Attached.State.There)?.file ?: return null) }
    }

    /** An upload that was cut off begins anew: the Mac keeps no half of one. */
    private suspend fun send(id: Long, made: Prepared) {
        val upload = Upload(made.file, made.mime, made.name, made.kind)
        val size = upload.size.coerceAtLeast(1)
        var forgotten = false
        while (true) {
            // The system may empty the cache.
            if (!made.file.exists()) return change(id, Attached.State.Failed(words.text(R.string.attach_gone_here), why = null))
            if (!online.first()) {
                change(id, Attached.State.Waiting)
                online.first { it }
            }
            change(id, Attached.State.Sending(0f))
            val sent = uploads().upload(upload) { there -> scope.launch { progress(id, there.toFloat() / size) } }
            val failure = sent.exceptionOrNull() ?: return change(id, Attached.State.There(sent.getOrThrow()))
            val why = (failure as? NotTaken)?.why ?: Why.Other
            when {
                why == Why.Lost -> {
                    change(id, Attached.State.Waiting)
                    delay(AGAIN_MS)
                }
                why == Why.Gone && !forgotten -> forgotten = true
                else -> return change(id, Attached.State.Failed(failure.message.orEmpty(), why))
            }
        }
    }

    private fun progress(id: Long, share: Float) = _all.update { all ->
        all.map {
            val now = it.state
            if (it.id == id && now is Attached.State.Sending && share > now.share) it.copy(state = Attached.State.Sending(share.coerceAtMost(1f))) else it
        }
    }

    private fun change(id: Long, state: Attached.State) =
        _all.update { all -> all.map { if (it.id == id) it.copy(state = state) else it } }

    private fun drop(made: Prepared) {
        scope.launch(disk) { made.file.delete() }
    }

    companion object {
        /** After an upload that was cut off. */
        const val AGAIN_MS = 1_500L
    }
}
