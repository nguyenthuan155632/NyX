package dev.nyx.android.link

import kotlinx.serialization.Serializable

/** The repository of the folder of a tab. */
@Serializable
data class Repo(
    val id: String,
    /** The name of its folder. */
    val name: String,
    val folder: String,
    /** Null on a detached HEAD. */
    val branch: String?,
    /** The agent that runs in this repository and can write a message or mend a refused commit. */
    val agent: String? = null,
)

@Serializable
data class GitStatus(val files: List<ChangedFile>)

/** A file with changes. One that is staged only in part is there twice. */
@Serializable
data class ChangedFile(
    val path: String,
    val kind: Kind,
    val staged: Boolean,
    val added: Int,
    val removed: Int,
    /** Where a renamed file was before. */
    val from: String? = null,
) {
    @Serializable
    enum class Kind { Modified, Added, Deleted, Renamed, Untracked, Conflicted }
}

@Serializable
data class FileDiff(
    val path: String,
    val hunks: List<Hunk>,
    /** There is more than was sent. */
    val truncated: Boolean = false,
    val binary: Boolean = false,
)

@Serializable
data class Hunk(
    val oldStart: Int,
    val newStart: Int,
    /** What git writes after the line numbers: the function the lines are in. */
    val section: String? = null,
    val lines: List<DiffLine>,
)

/** [old] is null for an added line, [new] for a removed one. */
@Serializable
data class DiffLine(val kind: Kind, val old: Int?, val new: Int?, val text: String) {
    @Serializable
    enum class Kind { Context, Added, Removed }
}

@Serializable
data class CommitDone(val id: String, val summary: String, val files: Int)

/** Why git did not do it: [what] in a sentence, and [words] as git or a hook printed them. */
@Serializable
data class GitRefusal(val what: String, val words: String)

class GitRefused(val refusal: GitRefusal) : Exception(refusal.what)
