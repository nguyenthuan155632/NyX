package dev.nyx.android.changes.discard

import dev.nyx.android.R
import dev.nyx.android.changes.name
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Discard
import dev.nyx.android.words.Words

// What the person is told before anything is discarded. Pure functions.

/**
 * Whether to discard [files] of [repo]. Of those in [staged] a part is staged. [left] others cannot be discarded, and
 * [later] can, but not all at once.
 */
data class Question(val repo: String, val files: List<ChangedFile>, val staged: Set<String>, val left: Int = 0, val later: Int = 0)

fun Question.title(words: Words): String =
    files.singleOrNull()?.let { words.text(R.string.discard_title_one, it.name) } ?: words.plural(R.plurals.discard_title, files.size, files.size)

/** The first few paths, and how many more there are. */
fun Question.named(words: Words): List<String> {
    val shown = if (files.size <= NAMED + 1) files.size else NAMED
    val more = files.size - shown
    return files.take(shown).map { it.path } + listOfNotNull(if (more > 0) words.text(R.string.discard_more, more) else null)
}

/** What becomes of them, in a sentence for each kind. */
fun Question.outcome(words: Words): List<String> {
    val toStaged = files.count { it.discard == Discard.Restore && it.path in staged }
    val toCommit = files.count { it.discard == Discard.Restore && it.path !in staged }
    val removed = files.count { it.discard == Discard.Remove }
    if (files.size == 1) {
        return listOf(
            words.text(
                when {
                    removed == 1 -> R.string.discard_removes
                    toStaged == 1 -> R.string.discard_to_staged
                    else -> R.string.discard_to_commit
                },
            ),
        )
    }
    return listOf(
        toCommit to R.plurals.discard_to_commit_many,
        toStaged to R.plurals.discard_to_staged_many,
        removed to R.plurals.discard_removes_many,
        left to R.plurals.discard_left,
        later to R.plurals.discard_later,
    ).filter { (count, _) -> count > 0 }.map { (count, text) -> words.plural(text, count, count) }
}

private const val NAMED = 4
