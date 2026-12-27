package dev.nyx.android.changes

import androidx.annotation.StringRes
import dev.nyx.android.R
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Repo
import dev.nyx.android.words.Words
import dev.nyx.android.words.clockTime
import java.time.ZoneId

// How the screen of the changes sorts and words a status. Pure functions.

/** The files as they are listed: what is staged, then what is not. */
data class FileGroups(val staged: List<ChangedFile>, val unstaged: List<ChangedFile>) {
    /** Every file in the order that Next file goes through them. */
    val all: List<ChangedFile> get() = staged + unstaged

    /** What one tap stages. For git a staged file is a solved one, so each file in conflict is staged by itself. */
    val stageable: List<ChangedFile> get() = unstaged.filter { it.kind != Kind.Conflicted }
}

/** Keeps the order of git, but a conflict comes first: nothing can be committed before it is gone. */
fun fileGroups(status: GitStatus): FileGroups {
    // Told twice it would be in the list twice, which cannot be shown.
    val (staged, unstaged) = status.files.distinctBy { it.key }.sortedBy { it.kind != Kind.Conflicted }.partition { it.staged }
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
@get:StringRes
val Kind.word: Int
    get() = when (this) {
        Kind.Modified -> R.string.changes_changed
        Kind.Added -> R.string.changes_new
        Kind.Untracked -> R.string.changes_untracked
        Kind.Deleted -> R.string.changes_deleted
        Kind.Renamed -> R.string.changes_renamed
        Kind.Conflicted -> R.string.changes_conflict
    }

fun files(count: Int, words: Words): String = words.plural(R.plurals.changes_files, count, count)

fun commitLabel(staged: Int, words: Words): String =
    if (staged == 0) words.text(R.string.changes_stage_first) else words.plural(R.plurals.changes_commit_files, staged, staged)

/** "On fix/login-timeout, 2 files, 16 added and 7 removed". Of the lines only what there is. */
fun commitContent(repo: Repo, staged: List<ChangedFile>, words: Words): String {
    val place = repo.branch?.let { words.text(R.string.changes_on, it) } ?: words.text(R.string.changes_on_detached)
    val added = staged.sumOf { it.added }
    val removed = staged.sumOf { it.removed }
    val files = files(staged.size, words)
    return when {
        added > 0 && removed > 0 -> words.text(R.string.changes_content, place, files, added, removed)
        added > 0 -> words.text(R.string.changes_content_added, place, files, added)
        removed > 0 -> words.text(R.string.changes_content_removed, place, files, removed)
        else -> words.text(R.string.changes_content_files, place, files)
    }
}

/** Without [readAt] nothing was read before the Mac went. */
fun offlineText(readAt: Long?, words: Words, hours24: Boolean, zone: ZoneId = ZoneId.systemDefault()): String {
    if (readAt == null) return words.text(R.string.home_offline)
    return words.text(R.string.home_offline_at, clockTime(readAt, zone, hours24))
}
