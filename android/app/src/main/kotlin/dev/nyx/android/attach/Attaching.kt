package dev.nyx.android.attach

import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.link.MOST_PICTURES

/** What a page needs to send pictures with its text. [takes] is false while the Mac would take none. */
class Attaching(val outgoing: Outgoing, val outbox: Outbox, val takes: Boolean)

/** What was written comes back when the system had to end the app. */
@Composable
fun rememberDraft(given: Draft?): Draft {
    var backup by rememberSaveable { mutableStateOf("") }
    val draft = remember(given) {
        (given ?: Draft()).also { if (!it.touched && backup.isNotEmpty()) it.text = backup }
    }
    LaunchedEffect(draft) { snapshotFlow { draft.text }.collect { backup = it } }
    return draft
}

/** The pictures beside a field, as the field shows them. */
@Stable
class AttachField internal constructor(private val attaching: Attaching) {
    val outgoing get() = attaching.outgoing
    val takes get() = attaching.takes
    internal var choosing by mutableStateOf(false)

    fun choose() {
        choosing = true
    }

    internal fun add(uris: List<Uri>) = outgoing.add(uris.map { attaching.outbox.source(it) })

    /** From the keyboard or another app beside this one. */
    val onPicture: OnPicture = { uri, letGo ->
        if (outgoing.pictures.room == 0) letGo()
        outgoing.add(listOf(attaching.outbox.source(uri, letGo)))
    }

    internal val files get() = attaching.outbox.files
}

@Composable
fun rememberAttachField(attaching: Attaching?): AttachField? =
    remember(attaching?.outgoing, attaching?.takes) { attaching?.let(::AttachField) }

/** The sheet that asks for pictures. It has to be there as long as the page, for what comes back from another app. */
@Composable
fun AttachFieldSheet(field: AttachField?) {
    if (field == null) return
    val all by field.outgoing.pictures.all.collectAsStateWithLifecycle()
    AttachSheet((MOST_PICTURES - all.size).coerceAtLeast(1), field.files, field::add, { field.choosing = false }, field.choosing)
}
