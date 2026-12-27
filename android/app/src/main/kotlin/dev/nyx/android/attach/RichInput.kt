package dev.nyx.android.attach

import android.app.Activity
import android.net.Uri
import android.os.Bundle
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputContentInfo
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.draganddrop.dragAndDropTarget
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTarget
import androidx.compose.ui.draganddrop.toAndroidDragEvent
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.PlatformTextInputInterceptor
import androidx.compose.ui.platform.PlatformTextInputMethodRequest

/** A picture from elsewhere, and what lets go of the right to read it. */
typealias OnPicture = (uri: Uri, letGo: () -> Unit) -> Unit

/** Has the keyboard offer its pictures in the text fields of [content]. Without [onPicture] it does not. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun TakesPictures(onPicture: OnPicture?, content: @Composable () -> Unit) {
    val take by rememberUpdatedState(onPicture)
    val interceptor = remember {
        PlatformTextInputInterceptor { request, next ->
            next.startInputMethod(
                PlatformTextInputMethodRequest { info ->
                    val connection = request.createInputConnection(info)
                    if (take == null) connection else connection.takingPictures(info) { uri, letGo -> take?.invoke(uri, letGo) ?: letGo() }
                },
            )
        }
    }
    InterceptPlatformTextInput(interceptor, content)
}

internal fun InputConnection.takingPictures(info: EditorInfo, take: OnPicture): InputConnection {
    info.contentMimeTypes = arrayOf("image/*")
    return object : InputConnectionWrapper(this, false) {
        override fun commitContent(content: InputContentInfo, flags: Int, options: Bundle?): Boolean {
            if (!content.description.hasPicture()) return false
            val asks = flags and InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION != 0
            try {
                if (asks) content.requestPermission()
            } catch (_: RuntimeException) {
                // The keyboard has gone, or takes it back.
                return false
            }
            take(content.contentUri) { if (asks) content.releasePermission() }
            return true
        }
    }
}

/** Takes pictures that are dragged here from another app beside this one. */
@Composable
fun Modifier.dropsPictures(onPicture: OnPicture?): Modifier {
    if (onPicture == null) return this
    val activity = LocalActivity.current
    val take by rememberUpdatedState(onPicture)
    val target = remember(activity) {
        object : DragAndDropTarget {
            override fun onDrop(event: DragAndDropEvent): Boolean = drop(event, activity) { uri, letGo -> take(uri, letGo) }
        }
    }
    return dragAndDropTarget({ it.toAndroidDragEvent().clipDescription.hasPicture() }, target)
}

private fun drop(event: DragAndDropEvent, activity: Activity?, take: OnPicture): Boolean {
    val drag = event.toAndroidDragEvent()
    val clip = drag.clipData ?: return false
    val uris = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
    if (uris.isEmpty()) return false
    val right = activity?.requestDragAndDropPermissions(drag)
    var left = uris.size
    uris.forEach { uri -> take(uri) { if (--left == 0) right?.release() } }
    return true
}
