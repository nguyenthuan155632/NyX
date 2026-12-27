package dev.nyx.android.attach

import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.Upload
import dev.nyx.android.link.UploadLink
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import java.io.File

/** Takes pictures, one part each 100 ms, or says no as it was told. */
class ScriptedUploads : UploadLink {
    val uploads = mutableListOf<String>()
    val handed = mutableListOf<String>()
    var uploadFails = ArrayDeque<Why>()
    var useFails = ArrayDeque<Why>()
    var givenUp = 0
    var handMs = 100L

    /** The picture that gets no further than this part of it. */
    var stuck: Pair<String, Int>? = null

    override suspend fun upload(picture: Upload, onSent: (Int) -> Unit): Result<String> {
        var done = false
        try {
            for (part in 1..4) {
                delay(100)
                onSent(picture.bytes.size * part / 4)
                if (stuck == picture.name to part) awaitCancellation()
            }
            done = true
        } finally {
            if (!done) givenUp++
        }
        uploadFails.removeFirstOrNull()?.let { return Result.failure(NotTaken(it, "no: $it")) }
        uploads += picture.name
        return Result.success("${picture.name}#${uploads.size}")
    }

    override suspend fun reply(pane: Long, text: String, files: List<String>) = use("$pane '$text' $files")

    override suspend fun paste(pane: Long, file: String) = use("$pane $file")

    private suspend fun use(what: String): Result<Unit> {
        delay(handMs)
        useFails.removeFirstOrNull()?.let { return Result.failure(NotTaken(it, "no: $it")) }
        handed += what
        return Result.success(Unit)
    }
}

/** A file that stands for a picture. */
fun picture(name: String): PictureSource = {
    val file = File.createTempFile("picture", null).apply {
        deleteOnExit()
        writeBytes(ByteArray(400))
    }
    Prepared(file, "image/png", name, null)
}
