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

    /** Commits what is staged. When git or a hook refuses, the failure is a [GitRefused]. */
    suspend fun commit(repo: String, message: String): Result<CommitDone>

    /** Has [Repo.agent] write a message for what is staged. */
    suspend fun writeMessage(repo: String): Result<String>

    /** Hands [refusal] to [Repo.agent] to mend. */
    suspend fun askToMend(repo: String, refusal: GitRefusal): Result<Unit>
}
