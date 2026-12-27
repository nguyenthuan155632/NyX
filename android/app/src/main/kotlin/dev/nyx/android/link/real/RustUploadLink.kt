package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.Upload
import dev.nyx.android.link.UploadLink
import dev.nyx.android.words.Words
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

/** Pictures and other files for a real Mac. */
internal class RustUploadLink(private val wire: Wire) : UploadLink {
    /** The Mac takes no more at once on one connection. */
    private val turns = Semaphore(2)

    override suspend fun upload(what: Upload, onSent: (Int) -> Unit): Result<String> =
        when (val answer = turns.withPermit { wire.upload(what, STEP_MS) { onSent(it) } }) {
            is Answer.Ok -> Result.success(answer.value.file)
            is Answer.Failed -> Result.failure(wire.words.notTaken(wire.words.text(if (what.kind == Upload.Kind.Picture) R.string.do_send_the_picture else R.string.do_send_the_file), answer.error, begun = false))
        }

    override suspend fun reply(pane: Long, text: String, files: List<String>) =
        use(wire.words.text(R.string.do_send_it), Request.AgentReply(pane, text, files), REPLY_MS)

    override suspend fun paste(pane: Long, file: String) =
        use(wire.words.text(R.string.do_paste_its_path), Request.TermPasteFile(pane, file), REQUEST_MS)

    private suspend fun use(what: String, request: Request, timeoutMs: Long): Result<Unit> {
        val begun = wire.session.value != null
        return when (val answer = wire.ask(request, timeoutMs)) {
            is Answer.Ok -> Result.success(Unit)
            is Answer.Failed -> Result.failure(wire.words.notTaken(what, answer.error, begun))
        }
    }

    private companion object {
        /** For each part, however many there are. */
        const val STEP_MS = 30_000L

        /** The Mac pastes each picture by itself and gives the agent time to read it: 15 seconds for all of that. */
        const val REPLY_MS = 25_000L
    }
}

/**
 * What an error is about. The Mac says it in words alone. With [begun] the Mac may have done what was asked although no
 * answer came.
 */
internal fun Words.notTaken(what: String, error: CoreError, begun: Boolean): NotTaken {
    val text = error.text.orEmpty()
    val why = when {
        error.leavesOpen -> if (begun) Why.MayBeThere else Why.Lost
        error.kind == CoreError.REFUSED -> when {
            "in the prompt of the agent" in text -> Why.MayBeThere
            "Let phones send pictures" in text -> Why.Off
            "this pane is kept on the Mac" in text -> Why.Kept
            "answer that first" in text -> Why.Asks
            "send it again" in text || "send the picture again" in text -> Why.Gone
            else -> Why.Other
        }
        else -> Why.Other
    }
    val said = error.kind == CoreError.REFUSED && why != Why.Other && why != Why.Gone
    return NotTaken(why, if (said) sentence(text) else couldNot(what, error))
}
