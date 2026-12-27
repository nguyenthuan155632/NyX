package dev.nyx.android.terminal

import android.widget.Toast
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.attach.AttachSheet
import dev.nyx.android.attach.Outbox
import dev.nyx.android.attach.Pasting
import dev.nyx.android.attach.PastingState
import dev.nyx.android.attach.copiedPicture
import dev.nyx.android.attach.copiedPictures
import dev.nyx.android.link.Feature
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Upload

/** How a terminal takes a picture or a file. The Mac pastes its path. */
internal class TerminalPictures(
    val pasting: Pasting,
    val state: PastingState?,
    val choose: () -> Unit,
    /** Sends the picture on the clipboard. False when there is none, or a text as well. */
    val pasteCopied: () -> Boolean,
)

/** Null while the Mac takes nothing. It brings the sheet that asks for one, and tells when its path was pasted. */
@Composable
internal fun rememberTerminalPictures(outbox: Outbox?, link: NyxLink, pane: Long): TerminalPictures? {
    val features by link.features.collectAsStateWithLifecycle()
    val limits by link.limits.collectAsStateWithLifecycle()
    if (outbox == null || Feature.Uploads !in features.orEmpty()) return null
    val context = LocalContext.current
    val pasting = remember(outbox, pane) { outbox.terminal(pane) }
    val pictures by pasting.pictures.all.collectAsStateWithLifecycle()
    var choosing by remember { mutableStateOf(false) }
    LaunchedEffect(pasting) {
        pasting.pasted.collect { kind ->
            val said = if (kind == Upload.Kind.Document) R.string.attach_pasted_file else R.string.attach_pasted
            Toast.makeText(context, said, Toast.LENGTH_LONG).show()
        }
    }
    LaunchedEffect(pasting) {
        pasting.dropped.collect { Toast.makeText(context, R.string.attach_dropped, Toast.LENGTH_LONG).show() }
    }
    AttachSheet(
        1,
        outbox.files,
        { pasting.send(outbox.source(it.first())) },
        { choosing = false },
        choosing,
        onFiles = if (limits.file != null) ({ pasting.send(outbox.document(it.first())) }) else null,
    )
    return TerminalPictures(
        pasting,
        pictures.firstOrNull()?.let { PastingState(it, pasting.problem) },
        choose = { choosing = true },
        pasteCopied = {
            val uri = if (context.copiedPicture()) context.copiedPictures().firstOrNull() else null
            if (uri != null) pasting.send(outbox.source(uri))
            uri != null
        },
    )
}
