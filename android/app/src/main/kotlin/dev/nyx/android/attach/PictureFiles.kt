package dev.nyx.android.attach

import android.content.Context
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File
import java.util.UUID

/** The files of pictures on their way to the Mac, in the cache. Each goes once it was used, and at the latest after a day. */
class PictureFiles(private val cache: File) {
    constructor(context: Context) : this(File(context.cacheDir, FOLDER))

    private val ready get() = File(cache, "ready")
    private val camera get() = File(cache, CAMERA)

    fun prepared(): File = inside(ready, "picture")

    /** Where the camera app puts a photo. It may write to this file and to no other. */
    fun photo(context: Context): Uri =
        FileProvider.getUriForFile(context, authority(context), inside(camera, "jpg").apply { createNewFile() })

    /** Deletes the file behind [uri] when it is one of [photo]. Another app may have made [uri], so only its last name counts. */
    fun drop(uri: Uri, context: Context) {
        if (uri.authority == authority(context)) uri.lastPathSegment?.let { File(camera, File(it).name).delete() }
    }

    fun clean(now: Long = System.currentTimeMillis()) {
        for (folder in listOf(ready, camera)) {
            folder.listFiles().orEmpty().filter { now - it.lastModified() > KEPT_MS }.forEach { it.delete() }
        }
    }

    /** Deletes what was on its way when the app was ended: nobody knows of it any more. [started] is when this one began. */
    fun leftOver(started: Long) = ready.listFiles().orEmpty().filter { it.lastModified() < started }.forEach { it.delete() }

    private fun inside(folder: File, end: String): File {
        folder.mkdirs()
        return File(folder, "${UUID.randomUUID()}.$end")
    }

    companion object {
        /** The same as in `shared_files.xml`. */
        private const val FOLDER = "attach"
        private const val CAMERA = "camera"
        const val KEPT_MS = 24 * 60 * 60 * 1000L

        fun authority(context: Context) = "${context.packageName}.shared"
    }
}
