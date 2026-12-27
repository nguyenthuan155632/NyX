package dev.nyx.android.link.fake

import android.graphics.BitmapFactory
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.Upload
import dev.nyx.android.link.UploadLink
import kotlinx.coroutines.delay

/** The pictures and files the phone sent to the Mac that is not there, by their words. */
class FakeAlbum {
    /** The file itself goes from the phone once it was handed on. [bytes] are those of a picture. */
    class Kept(val name: String, val mime: String, val size: Int, val bytes: ByteArray?)

    private val kept = mutableMapOf<String, Kept>()

    operator fun get(word: String): Kept? = kept[word]

    fun keep(upload: Upload): String = "sent ${kept.size + 1}".also {
        val bytes = if (upload.kind == Upload.Kind.Picture) upload.file.readBytes() else null
        kept[it] = Kept(upload.name, upload.mime, upload.size, bytes)
    }

    fun file(word: String): SentFile? = kept[word]?.takeIf { it.bytes == null }?.let { SentFile(it.name, it.size.toLong()) }

    fun ref(word: String): PictureRef? = kept[word]?.let { upload ->
        val bytes = upload.bytes ?: return null
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
        PictureRef(word, upload.name, PictureRef.Source.Prompt, size.outWidth, size.outHeight)
    }
}

/** Takes pictures and files with believable delays, and shows them in the sample. What goes wrong [next] is for the debug menu. */
class FakeUploadLink(
    private val link: NyxLink,
    private val album: FakeAlbum,
    private val agents: FakeAgentLink,
    private val terminals: FakeTerminalLink,
) : UploadLink {
    /** Something that goes wrong once. */
    enum class Hitch(val label: String) {
        SwitchedOff("Pictures are switched off on the Mac"),
        Forgotten("The Mac forgot the picture"),
        MayBeThere("The picture may be in the prompt"),
        Stuck("The upload never ends"),
    }

    var next: Hitch? = null

    private fun trips(hitch: Hitch) = (next == hitch).also { if (it) next = null }

    override suspend fun upload(what: Upload, onSent: (Int) -> Unit): Result<String> {
        if (trips(Hitch.SwitchedOff)) return no(Why.Off, OFF)
        val stuck = trips(Hitch.Stuck)
        for (step in 0..STEPS) {
            if (!link.state.value.isUp) return no(Why.Lost, "Couldn’t send the picture: the connection was lost.")
            onSent(what.size / STEPS * step)
            delay(if (stuck && step == STEPS / 2) Long.MAX_VALUE else STEP_MS)
        }
        return Result.success(album.keep(what))
    }

    override suspend fun reply(pane: Long, text: String, files: List<String>): Result<Unit> {
        delay(REPLY_MS)
        if (!link.state.value.isUp) return no(Why.Lost, "Couldn’t send it: the connection was lost.")
        if (trips(Hitch.Forgotten)) return no(Why.Gone, "Couldn’t send it: send it again.")
        if (trips(Hitch.MayBeThere)) return no(Why.MayBeThere, MAY_BE_THERE)
        val taken = agents.hand(pane, text, files.mapNotNull(album::ref), files.mapNotNull(album::file))
        return if (taken) Result.success(Unit) else no(Why.Asks, "The agent asks something now: answer that first.")
    }

    override suspend fun paste(pane: Long, file: String): Result<Unit> {
        delay(STEP_MS)
        if (trips(Hitch.Forgotten)) return no(Why.Gone, "Couldn’t paste its path: send it again.")
        val name = album[file]?.name ?: return no(Why.Gone, "Couldn’t paste its path: send it again.")
        terminals.paste(pane, "'/Users/sam/Library/Caches/Nyx/phone-uploads/4f/$name' ")
        return Result.success(Unit)
    }

    private fun <T> no(why: Why, message: String): Result<T> = Result.failure(NotTaken(why, message))

    companion object {
        const val STEPS = 8
        const val STEP_MS = 180L
        const val REPLY_MS = 600L
        const val OFF = "Phones may not send pictures and files: turn on “Let phones send pictures and files” in the Phone panel on the Mac."
        const val MAY_BE_THERE =
            "The picture may be in the prompt of the agent, but was not sent: that took too long."
    }
}
