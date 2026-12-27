package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** The Git panel of the NyX on the Mac. A failure carries words for the person. */
interface GitLink {
    /** The repositories of the open tabs, or null while the Mac has not said which there are. */
    val repos: StateFlow<List<Repo>?>

    fun status(repo: String): StateFlow<Loaded<GitStatus>>

    /** Reads the status again. Returns when it has been read. */
    suspend fun refresh(repo: String): Result<Unit>

    suspend fun diff(repo: String, path: String, staged: Boolean): Result<FileDiff>

    suspend fun stage(repo: String, paths: List<String>): Result<Unit>

    suspend fun unstage(repo: String, paths: List<String>): Result<Unit>

    /**
     * Discards what is not staged of the files, all of them or none. It is never kept for later: without the Mac it fails
     * at once. The failure is an [Unheard] when the answer was lost on its way.
     */
    suspend fun discard(repo: String, paths: List<String>): Result<GitDiscarded>

    /** Takes that back, with [GitDiscarded.undo]. */
    suspend fun undoDiscard(repo: String, undo: String): Result<Unit>

    /** Commits what is staged. When git or a hook refuses, the failure is a [GitRefused]. */
    suspend fun commit(repo: String, message: String): Result<CommitDone>

    /** Has [Repo.agent] write a message for what is staged. */
    suspend fun writeMessage(repo: String): Result<String>

    /** Hands [refusal] to [Repo.agent] to mend. */
    suspend fun askToMend(repo: String, refusal: GitRefusal): Result<Unit>
}
