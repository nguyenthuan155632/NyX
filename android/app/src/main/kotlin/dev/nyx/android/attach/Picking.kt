package dev.nyx.android.attach

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.activity.result.contract.ActivityResultContracts.PickMultipleVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.activity.result.contract.ActivityResultContracts.TakePicture
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.core.content.ContextCompat
import androidx.core.content.getSystemService
import androidx.core.net.toUri
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.MOST_PICTURES

/** The ways to a picture or a file. [paste] is there while the clipboard holds a picture, and [files] when the Mac takes any file. */
class Picking(
    val library: () -> Unit,
    val camera: () -> Unit,
    val paste: (() -> Unit)?,
    /** The camera app opens only for an app that may use the camera itself, as this one asks for it to scan the code. */
    val cameraAllowed: Boolean = true,
    val files: (() -> Unit)? = null,
)

/** Starts a new session of the agent. [note] says what it is like. One without [start] is under way. */
class SessionRow(val note: String, val start: (() -> Unit)?)

/**
 * Asks where the pictures come from, for up to [room] of them. [onPicked] is called when there are some, and [onFiles],
 * without which only pictures are offered, with files that go as they are.
 */
@Composable
fun AttachSheet(
    room: Int,
    files: PictureFiles,
    onPicked: (List<Uri>) -> Unit,
    onDismiss: () -> Unit,
    open: Boolean,
    onFiles: ((List<Uri>) -> Unit)? = null,
    session: SessionRow? = null,
    /** Whether there are pictures to be asked for. */
    takes: Boolean = true,
) {
    val picking = rememberPicking(open, room, files, onPicked, onFiles)
    if (open) PickingSheet(picking.takeIf { takes }, onDismiss, session)
}

/** With a [session], that is a group of its own below the ways to a picture. */
@Composable
fun PickingSheet(picking: Picking?, onDismiss: () -> Unit, session: SessionRow? = null) = NyxSheet(onDismiss, stringResource(titleOf(picking, session))) { close ->
    if (picking != null) PickingRows(picking, close)
    if (session != null) {
        ListCard {
            ListRow(
                stringResource(R.string.new_session),
                // Still the same button for a screen reader, which says that it can't be tapped now.
                if (session.start == null) Modifier.semantics(mergeDescendants = true) { role = Role.Button; disabled() } else Modifier,
                note = session.note,
                glyph = Glyphs.Chat,
                onClick = session.start?.let { start -> { close(start) } },
            )
        }
    }
}

private fun titleOf(picking: Picking?, session: SessionRow?): Int = when {
    session != null -> R.string.attach_title_more
    picking?.files == null -> R.string.attach_title
    else -> R.string.attach_title_any
}

@Composable
private fun PickingRows(picking: Picking, close: (then: () -> Unit) -> Unit) = ListCard {
    ListRow(stringResource(R.string.attach_library), glyph = Glyphs.Picture, onClick = { close(picking.library) })
    RowDivider(afterGlyph = true)
    ListRow(
        stringResource(R.string.attach_camera),
        note = if (picking.cameraAllowed) null else stringResource(R.string.attach_camera_denied),
        glyph = Glyphs.Camera,
        onClick = { close(picking.camera) },
    )
    if (picking.files != null) {
        RowDivider(afterGlyph = true)
        ListRow(stringResource(R.string.attach_file), glyph = Glyphs.File, onClick = { close(picking.files) })
    }
    if (picking.paste != null) {
        RowDivider(afterGlyph = true)
        ListRow(stringResource(R.string.attach_paste), glyph = Glyphs.Paste, onClick = { close(picking.paste) })
    }
}

@Composable
private fun rememberPicking(
    open: Boolean,
    room: Int,
    files: PictureFiles,
    onPicked: (List<Uri>) -> Unit,
    onFiles: ((List<Uri>) -> Unit)?,
): Picking {
    val context = LocalContext.current
    val picked by rememberUpdatedState(onPicked)
    fun give(uris: List<Uri>) {
        if (uris.isNotEmpty()) picked(uris)
    }
    val several = rememberLauncherForActivityResult(PickMultipleVisualMedia(MOST_PICTURES)) { give(it) }
    val one = rememberLauncherForActivityResult(PickVisualMedia()) { give(listOfNotNull(it)) }
    val pickedFiles by rememberUpdatedState(onFiles)
    val documents = rememberLauncherForActivityResult(OpenMultipleDocuments()) { if (it.isNotEmpty()) pickedFiles?.invoke(it) }
    val document = rememberLauncherForActivityResult(OpenDocument()) { if (it != null) pickedFiles?.invoke(listOf(it)) }
    // The camera app may take so much room that this one is started again.
    var photo by rememberSaveable { mutableStateOf<String?>(null) }
    val take = rememberLauncherForActivityResult(TakePicture()) { taken ->
        val uri = photo?.toUri()
        photo = null
        if (uri != null) if (taken) give(listOf(uri)) else files.drop(uri, context)
    }
    fun start(what: () -> Unit) = try {
        what()
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, R.string.attach_no_app, Toast.LENGTH_SHORT).show()
    }
    fun photograph() = start {
        val uri = files.photo(context)
        photo = uri.toString()
        take.launch(uri)
    }
    // Who paired without scanning was never asked. After a second refusal the system says no at once, without its dialog,
    // and only its settings help.
    var askedAt by remember { mutableLongStateOf(0L) }
    val ask = rememberLauncherForActivityResult(RequestPermission()) { granted ->
        when {
            granted -> photograph()
            SystemClock.elapsedRealtime() - askedAt < NO_DIALOG_MS ->
                context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))
        }
    }
    // Asked as the sheet opens: the user may have copied something or allowed the camera meanwhile.
    val allowed = remember(open) { context.mayUseCamera() }
    val copied = remember(open) { open && context.copiedPicture() }
    return Picking(
        library = {
            start {
                if (room > 1) {
                    several.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly, maxItems = room))
                } else {
                    one.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly))
                }
            }
        },
        camera = {
            if (context.mayUseCamera()) {
                photograph()
            } else {
                askedAt = SystemClock.elapsedRealtime()
                ask.launch(Manifest.permission.CAMERA)
            }
        },
        paste = if (copied) ({ give(context.copiedPictures()) }) else null,
        cameraAllowed = allowed,
        files = if (onFiles != null) ({ start { (if (room > 1) documents else document).launch(arrayOf("*/*")) } }) else null,
    )
}

/** An answer that comes sooner was not given by a person. */
private const val NO_DIALOG_MS = 400L

private fun Context.mayUseCamera(): Boolean =
    ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

internal fun ClipDescription?.hasPicture(): Boolean = this?.hasMimeType("image/*") == true

/** Only what kind of thing is copied, which Android does not tell the user of. */
internal fun Context.copiedPicture(): Boolean {
    val copied = getSystemService<ClipboardManager>()?.primaryClipDescription
    return copied.hasPicture() && copied?.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN) != true
}

/** Reads the clipboard, for a tap that asks for it. */
internal fun Context.copiedPictures(): List<Uri> {
    val clip = getSystemService<ClipboardManager>()?.primaryClip ?: return emptyList()
    return (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
}
