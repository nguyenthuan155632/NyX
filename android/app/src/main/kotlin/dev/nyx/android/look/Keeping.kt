package dev.nyx.android.look

import android.content.ClipData
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import dev.nyx.android.link.PictureData
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Before Android 10 an app needs to be allowed to write to all photos for this. There a picture can be shared. */
val canSave: Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q

/** Puts the picture into the photos of the phone. Whether that worked. */
@RequiresApi(Build.VERSION_CODES.Q)
suspend fun Context.saveToPhotos(picture: PictureData, name: String): Boolean = withContext(Dispatchers.IO) {
    val about = ContentValues().apply {
        put(MediaStore.Images.Media.DISPLAY_NAME, fileName(name, picture.mime))
        put(MediaStore.Images.Media.MIME_TYPE, picture.mime)
        put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/NyX")
        put(MediaStore.Images.Media.IS_PENDING, 1)
    }
    val place = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, about) ?: return@withContext false
    try {
        val out = contentResolver.openOutputStream(place) ?: throw IOException("no place for $place")
        out.use { it.write(picture.bytes) }
        contentResolver.update(place, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
        true
    } catch (_: IOException) {
        contentResolver.delete(place, null, null)
        false
    }
}

/** What hands the picture to another app. The file is one of a kind in the cache, and only that app may read it. */
suspend fun Context.shareIntent(picture: PictureData, name: String): Intent? = withContext(Dispatchers.IO) {
    try {
        val folder = File(cacheDir, "shared").apply {
            deleteRecursively()
            mkdirs()
        }
        val file = File(folder, fileName(name, picture.mime)).apply { writeBytes(picture.bytes) }
        val address = FileProvider.getUriForFile(this@shareIntent, "$packageName.shared", file)
        val send = Intent(Intent.ACTION_SEND)
            .setType(picture.mime)
            .putExtra(Intent.EXTRA_STREAM, address)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(null, address)
        Intent.createChooser(send, null)
    } catch (_: IOException) {
        null
    }
}

/** "Checkout 2027-01-15 14.32.05.jpg". A name may have anything in it that a file must not. */
internal fun fileName(name: String, mime: String, at: Instant = Instant.now(), zone: ZoneId = ZoneId.systemDefault()): String {
    val plain = name.replace(Regex("[^\\p{L}\\p{N} _-]+"), " ").replace(Regex(" +"), " ").trim().take(40).trim().ifEmpty { "NyX" }
    val end = when (mime) {
        "image/png" -> "png"
        "image/webp" -> "webp"
        "image/gif" -> "gif"
        else -> "jpg"
    }
    return "$plain ${Stamp.format(at.atZone(zone))}.$end"
}

private val Stamp = DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm.ss", Locale.ENGLISH)
