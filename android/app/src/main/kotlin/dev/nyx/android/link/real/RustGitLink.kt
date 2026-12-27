package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.CommitDone
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitDiscarded
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Repo
import dev.nyx.android.link.Unheard
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.ConcurrentHashMap

/** The repositories of a real Mac. What nobody looks at is not watched. */
internal class RustGitLink(private val wire: Wire) : GitLink {
    private val _repos = MutableStateFlow<List<Repo>?>(null)
    override val repos: StateFlow<List<Repo>?> = _repos.asStateFlow()

    private val list = object : Watched(wire, Request.GitWatch(), Request.GitUnwatch()) {
        override fun lost() = Unit
        override fun refused(why: String) {
            _repos.compareAndSet(null, emptyList())
            wire.tell(wire.words.text(R.string.link_could_not, wire.words.text(R.string.do_read_the_repositories), why.trimEnd('.')))
        }
    }
    private val statuses = ConcurrentHashMap<String, Status>()

    private class Status(wire: Wire, repo: String) : Watched(wire, Request.GitWatch(repo), Request.GitUnwatch(repo)) {
        val value = MutableStateFlow<Loaded<GitStatus>>(Loaded.Loading)

        override fun lost() = value.update { it.old() }

        override fun refused(why: String) {
            value.value = Loaded.Failed(wire.words.sentence(why))
        }
    }

    init {
        list.whileRead(_repos)
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                when (event) {
                    is Event.GitRepos -> if (list.hears()) _repos.value = event.repos
                    is Event.GitChanged -> statuses[event.repo]?.run { if (hears()) value.value = event.status }
                    else -> Unit
                }
            }

            override fun up() = all().forEach { it.up() }
            override fun down() = all().forEach { it.down() }
            override fun forget() {
                _repos.value = null
                statuses.values.forEach { it.value.value = Loaded.Loading }
            }
        })
    }

    private fun all(): List<Watched> = statuses.values + list

    override fun status(repo: String): StateFlow<Loaded<GitStatus>> = statuses.computeIfAbsent(repo) {
        Status(wire, repo).also { it.whileRead(it.value) }
    }.value.asStateFlow()

    /** The Mac sends the status only when it is another one, so this is how it is known to be fresh. */
    override suspend fun refresh(repo: String): Result<Unit> =
        wire.act(wire.words.text(R.string.do_read_the_changes), Request.GitRefresh(repo), SLOW_MS)
            .onSuccess { statuses[repo]?.value?.update { it.freshAt(wire.now()) } }

    override suspend fun diff(repo: String, path: String, staged: Boolean): Result<FileDiff> =
        wire.read(wire.words.text(R.string.do_read_the_diff), Request.GitDiff(repo, path, staged))

    override suspend fun stage(repo: String, paths: List<String>) = wire.act(wire.words.text(R.string.do_stage), Request.GitStage(repo, paths))

    override suspend fun unstage(repo: String, paths: List<String>) =
        wire.act(wire.words.text(R.string.do_unstage), Request.GitUnstage(repo, paths))

    override suspend fun discard(repo: String, paths: List<String>): Result<GitDiscarded> =
        plainly(Request.GitDiscard(repo, paths)) { CoreJson.read<GitDiscarded>(it) }

    override suspend fun undoDiscard(repo: String, undo: String): Result<Unit> = plainly(Request.GitUndoDiscard(repo, undo)) { }

    /** The Mac says why not in sentences of its own, which are shown as they are. */
    private suspend fun <T> plainly(request: Request, read: (JsonElement) -> T): Result<T> {
        val on = wire.session.value ?: return Result.failure(NotDone(wire.words.text(R.string.link_not_connected)))
        return when (val answer = wire.ask(request, SLOWEST_MS, on)) {
            is Answer.Ok -> runCatching { read(answer.value) }.recoverCatching { throw Unheard(wire.words.text(R.string.link_answer_not_understood)) }
            is Answer.Failed ->
                if (answer.error.leavesOpen) Result.failure(Unheard(wire.words.sentence(wire.words.why(answer.error))))
                else Result.failure(NotDone(answer.error.text?.trim()?.ifEmpty { null } ?: wire.words.sentence(wire.words.why(answer.error))))
        }
    }

    override suspend fun commit(repo: String, message: String): Result<CommitDone> =
        wire.read<CommitAnswer>(wire.words.text(R.string.do_commit), Request.GitCommit(repo, message), SLOWEST_MS).mapCatching {
            when (it) {
                is CommitAnswer.Done -> CommitDone(it.id, it.summary, it.files)
                is CommitAnswer.Refused -> throw GitRefused(GitRefusal(it.what, it.words))
            }
        }

    override suspend fun writeMessage(repo: String): Result<String> =
        wire.read(wire.words.text(R.string.do_have_a_message_written), Request.GitWriteMessage(repo), SLOWEST_MS)

    override suspend fun askToMend(repo: String, refusal: GitRefusal) =
        wire.act(wire.words.text(R.string.do_ask_the_agent), Request.GitAskToMend(repo, refusal))

    @Serializable
    private sealed interface CommitAnswer {
        @Serializable
        @SerialName("done")
        class Done(val id: String, val summary: String, val files: Int) : CommitAnswer

        @Serializable
        @SerialName("refused")
        class Refused(val what: String, val words: String) : CommitAnswer
    }

    private companion object {
        const val SLOW_MS = 60_000L

        /** Hooks run the tests of whole projects, and an agent thinks. */
        const val SLOWEST_MS = 600_000L
    }
}

/** What the Mac sends all of, first and whenever it changes, once it is asked to. */
internal abstract class Watched(wire: Wire, override val opening: Request, override val closing: Request) :
    Followed(wire) {
    override fun opened(result: JsonElement) = Unit

    /** Watches for as long as anybody collects [flow]. */
    fun whileRead(flow: MutableStateFlow<*>) = wire.whileRead(flow, ::enter, ::leave)
}
