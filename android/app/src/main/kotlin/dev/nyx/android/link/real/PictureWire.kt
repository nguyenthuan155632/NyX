package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureData
import kotlinx.serialization.Serializable
import java.util.Base64

/** The Mac makes it smaller first, and it is large for a slow network. */
private const val PICTURE_TIMEOUT_MS = 30_000L

@Serializable
private class PictureReply(val mime: String, val data: String)

/** Reads the picture that [request] asks for. */
internal suspend fun Wire.picture(request: Request): Loaded<PictureData> =
    read<PictureReply>(words.text(R.string.do_read_the_picture), request, PICTURE_TIMEOUT_MS)
        .mapCatching { PictureData(Base64.getDecoder().decode(it.data), it.mime) }
        .fold({ Loaded.Ready(it) }, { Loaded.Failed(if (it is NotDone) it.message.orEmpty() else words.text(R.string.link_no_picture)) })
