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
import kotlinx.coroutines.flow.combine
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

/** What a page needs to send pictures and [files] with its text. [takes] is false while the Mac would take neither. */
class Attaching(val outgoing: Outgoing, val outbox: Outbox, val takes: Boolean, val files: Boolean = false)

/** What was written or just sent comes back when the system had to end the app, with the run of NyX it was written for. */
@Composable
fun rememberDraft(outgoing: Outgoing?): Draft {
    var text by rememberSaveable { mutableStateOf("") }
    var word by rememberSaveable { mutableStateOf<String?>(null) }
    var aside by rememberSaveable { mutableStateOf("") }
    var files by rememberSaveable { mutableStateOf(false) }
    var said by rememberSaveable { mutableStateOf("[]") }
    val draft = remember(outgoing) {
        outgoing?.restore(text, word, aside, files, Json.decodeFromString<List<Kept>>(said))
        outgoing?.draft ?: Draft().also { if (text.isNotEmpty()) it.text = text }
    }
    LaunchedEffect(draft) {
        snapshotFlow { Triple(draft.text, outgoing?.left, outgoing?.echoes?.kept().orEmpty()) }.collect { (now, left, echoes) ->
            text = now
            word = outgoing?.written
            aside = left?.text.orEmpty()
            said = Json.encodeToString(echoes)
        }
    }
    LaunchedEffect(outgoing) {
        if (outgoing == null) return@LaunchedEffect
        combine(outgoing.pictures.all, snapshotFlow { outgoing.gone || outgoing.left?.files == true }) { all, gone -> all.isNotEmpty() || gone }
            .collect { files = it }
    }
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

    /** The page is there. What another app gives before that was asked for before this one was started again. */
    internal var stands = false

    internal fun add(uris: List<Uri>) = outgoing.add(uris.map { attaching.outbox.source(it) }, asked = !stands)

    internal fun addFiles(uris: List<Uri>) = outgoing.add(uris.map(attaching.outbox::document), asked = !stands)

    val takesFiles get() = attaching.files

    /** From the keyboard or another app beside this one. */
    val onPicture: OnPicture = { uri, letGo ->
        if (outgoing.room == 0) letGo()
        outgoing.add(listOf(attaching.outbox.source(uri, letGo)))
    }

    internal val files get() = attaching.outbox.files
}

@Composable
fun rememberAttachField(attaching: Attaching?): AttachField? =
    remember(attaching?.outgoing, attaching?.takes, attaching?.files) { attaching?.let(::AttachField) }

/** The sheet that asks for pictures and files. It has to be there as long as the page, for what comes back from another app. */
@Composable
fun AttachFieldSheet(field: AttachField?, session: SessionRow? = null) {
    if (field == null) return
    val all by field.outgoing.pictures.all.collectAsStateWithLifecycle()
    val room = MOST_PICTURES - all.count { !field.outgoing.isWithEcho(it.id) }
    AttachSheet(
        room.coerceAtLeast(1),
        field.files,
        field::add,
        { field.choosing = false },
        field.choosing,
        onFiles = if (field.takesFiles) field::addFiles else null,
        session = session,
        // The sheet may be there for the session alone.
        takes = session == null || field.takes && room > 0,
    )
    LaunchedEffect(field) { field.stands = true }
}
