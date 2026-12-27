package dev.nyx.android.words

import dev.nyx.android.R
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Glyphs

/** "312 B", "48 KB", "3.4 MB". A limit such as 32 MB is a round number, so 1024 of one make one of the next. */
fun fileSize(bytes: Long, words: Words): String = when {
    bytes < 1024 -> words.text(R.string.size_bytes, bytes.toInt())
    bytes < 1024 * 1023.5 -> words.text(R.string.size_kilobytes, Math.round(bytes / 1024.0).toInt())
    else -> {
        val tenths = Math.round(bytes * 10 / (1024.0 * 1024.0))
        words.text(R.string.size_megabytes, if (tenths % 10 == 0L || tenths >= 1000) "${tenths / 10}" else "${tenths / 10}.${tenths % 10}")
    }
}

/** What stands for a file, by the end of its [name]. */
fun fileGlyph(name: String?): Glyph = when (name.orEmpty().substringAfterLast('.', "").lowercase()) {
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "svg", "bmp", "tif", "tiff" -> Glyphs.Picture
    "zip", "gz", "tgz", "tar", "bz2", "xz", "zst", "7z", "rar", "dmg", "jar", "apk" -> Glyphs.Archive
    "mp4", "mov", "m4v", "mkv", "webm", "avi" -> Glyphs.Film
    "mp3", "m4a", "wav", "aac", "ogg", "flac" -> Glyphs.Microphone
    "txt", "md", "log", "csv", "json", "yaml", "yml", "toml", "xml", "html", "css", "js", "ts", "tsx", "jsx", "kt", "java",
    "rs", "py", "rb", "go", "c", "h", "cpp", "swift", "sh", "sql", "pdf", "doc", "docx", "rtf",
    -> Glyphs.TextFile
    else -> Glyphs.File
}
