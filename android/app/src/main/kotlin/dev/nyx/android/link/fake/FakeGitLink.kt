package dev.nyx.android.link.fake

import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.CommitDone
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Repo
import dev.nyx.android.link.valueOrNull
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * The Git panel of a Mac that is not there. Staging moves a file, a commit empties what is staged, and a commit
 * whose message has the word [REFUSED] in it is refused.
 */
class FakeGitLink(
    private val scope: CoroutineScope,
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : GitLink {
    private val _repos = MutableStateFlow(SampleChanges.repos)
    override val repos: StateFlow<List<Repo>?> = _repos.asStateFlow()

    private val files = mapOf(
        SampleChanges.API to SampleChanges.apiServer,
        SampleChanges.WEB to SampleChanges.web,
    )
    private val statuses = mutableMapOf<String, MutableStateFlow<Loaded<GitStatus>>>()

    override fun status(repo: String): StateFlow<Loaded<GitStatus>> = of(repo).asStateFlow()

    /** Read on the first request, as on the Mac. */
    private fun of(repo: String) = statuses.getOrPut(repo) {
        MutableStateFlow<Loaded<GitStatus>>(Loaded.Loading).also { status ->
            scope.launch {
                delay(READ_MS)
                status.value = ready(files[repo] ?: GitStatus(emptyList()))
            }
        }
    }

    private fun ready(status: GitStatus) = Loaded.Ready(status, readAt = now())

    override suspend fun refresh(repo: String): Result<Unit> {
        delay(READ_MS)
        change(repo) { it }
        return Result.success(Unit)
    }

    override suspend fun diff(repo: String, path: String, staged: Boolean): Result<FileDiff> {
        delay(DIFF_MS)
        return SampleChanges.diff(path)?.let { Result.success(it) }
            ?: Result.failure(NoSuchElementException("$path has no changes any more."))
    }

    override suspend fun stage(repo: String, paths: List<String>) = move(repo, paths, staged = true)

    override suspend fun unstage(repo: String, paths: List<String>) = move(repo, paths, staged = false)

    private suspend fun move(repo: String, paths: List<String>, staged: Boolean): Result<Unit> {
        delay(CHANGE_MS)
        change(repo) { files -> files.map { if (it.path in paths) it.copy(staged = staged) else it } }
        return Result.success(Unit)
    }

    override suspend fun commit(repo: String, message: String): Result<CommitDone> {
        delay(COMMIT_MS)
        if (REFUSED in message.lowercase()) return Result.failure(GitRefused(SampleChanges.refusal))
        val staged = of(repo).value.valueOrNull()?.files.orEmpty().count { it.staged }
        if (staged == 0) return Result.failure(GitRefused(GitRefusal("Nothing is staged.", "nothing to commit")))
        change(repo) { files -> files.filterNot { it.staged } }
        return Result.success(CommitDone("4f2a91c", message.lines().first(), staged))
    }

    override suspend fun writeMessage(repo: String): Result<String> {
        delay(AGENT_MS)
        return Result.success(SampleChanges.message)
    }

    override suspend fun askToMend(repo: String, refusal: GitRefusal): Result<Unit> {
        delay(CHANGE_MS)
        return Result.success(Unit)
    }

    private fun change(repo: String, edit: (List<ChangedFile>) -> List<ChangedFile>) = of(repo).update { old ->
        ready(GitStatus(edit(old.valueOrNull()?.files.orEmpty())))
    }

    companion object {
        const val REFUSED = "refuse"

        const val READ_MS = 500L
        const val DIFF_MS = 150L
        const val CHANGE_MS = 150L
        const val COMMIT_MS = 600L
        const val AGENT_MS = 1_500L
    }
}
