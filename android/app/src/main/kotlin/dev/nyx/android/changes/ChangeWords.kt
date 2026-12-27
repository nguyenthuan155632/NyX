package dev.nyx.android.changes

import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Repo
import dev.nyx.android.words.plural
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

// How the screen of the changes sorts and words a status. Pure functions.

/** The files as they are listed: what is staged, then what is not. */
data class FileGroups(val staged: List<ChangedFile>, val unstaged: List<ChangedFile>) {
    /** Every file in the order that Next file goes through them. */
    val all: List<ChangedFile> get() = staged + unstaged
}

/** Keeps the order of git, but a conflict comes first: nothing can be committed before it is gone. */
fun fileGroups(status: GitStatus): FileGroups {
    val (staged, unstaged) = status.files.sortedBy { it.kind != Kind.Conflicted }.partition { it.staged }
    return FileGroups(staged, unstaged)
}

/** One of the two entries that a file can have in the list. */
data class FileKey(val path: String, val staged: Boolean)

val ChangedFile.key get() = FileKey(path, staged)

/**
 * The file that is open after the status changed. One that was staged or unstaged is followed to its other group.
 * Null when it has no changes any more.
 */
fun FileGroups.follow(open: FileKey): FileKey? =
    all.find { it.key == open }?.key ?: all.find { it.path == open.path }?.key

val ChangedFile.name: String get() = path.trimEnd('/').substringAfterLast('/')

/** With its slash, and empty for a file at the top. */
val ChangedFile.folder: String
    get() = path.trimEnd('/').substringBeforeLast('/', "").let { if (it.isEmpty()) "" else "$it/" }

/** An untracked file is a new one, whether git knows it yet or not. */
val Kind.letter: String
    get() = when (this) {
        Kind.Modified -> "M"
        Kind.Added, Kind.Untracked -> "A"
        Kind.Deleted -> "D"
        Kind.Renamed -> "R"
        Kind.Conflicted -> "C"
    }

/** What a screen reader says in place of the letter. */
val Kind.word: String
    get() = when (this) {
        Kind.Modified -> "Changed"
        Kind.Added -> "New"
        Kind.Untracked -> "New, not tracked yet"
        Kind.Deleted -> "Deleted"
        Kind.Renamed -> "Renamed"
        Kind.Conflicted -> "In conflict"
    }

fun files(count: Int): String = "$count ${plural(count, "file", "files")}"

fun commitLabel(staged: Int): String = if (staged == 0) "Stage a file to commit" else "Commit ${files(staged)}"

/** "On fix/login-timeout, 2 files, 16 added and 7 removed". */
fun commitContent(repo: Repo, staged: List<ChangedFile>): String {
    val place = repo.branch?.let { "On $it" } ?: "On a detached HEAD"
    val added = staged.sumOf { it.added }
    val removed = staged.sumOf { it.removed }
    return "$place, ${files(staged.size)}, $added added and $removed removed"
}

fun offlineText(readAt: Long?, zone: ZoneId = ZoneId.systemDefault()): String {
    if (readAt == null) return "Mac offline. This is how it was last."
    val time = DateTimeFormatter.ofPattern("HH:mm").format(Instant.ofEpochSecond(readAt).atZone(zone))
    return "Mac offline. This is how it was at $time."
}
