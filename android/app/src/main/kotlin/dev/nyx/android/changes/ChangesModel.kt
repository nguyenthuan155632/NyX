package dev.nyx.android.changes

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.nyx.android.R
import dev.nyx.android.changes.discard.Discarding
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.CommitDone
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Once
import dev.nyx.android.link.Repo
import dev.nyx.android.link.Shown
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.Phrase
import dev.nyx.android.words.notDone
import dev.nyx.android.words.notSent
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** What the Git panel shows and what the person has begun there. It outlives a turn of the phone. */
class ChangesModel(private val link: GitLink, private val saved: SavedStateHandle) : ViewModel() {
    val shown = Shown()
    private val once = Once(viewModelScope)

    /** Null while the Mac has not said which there are. */
    private var known by mutableStateOf(link.repos.value)
    val repos: List<Repo> get() = known.orEmpty()

    /** There is no repository, or none that is known of. */
    val reposRead: Boolean get() = known != null

    /**
     * The chosen repository. While none is chosen or the chosen one is gone it is the first one, and stays that one when
     * the others change places: what is staged and committed must not become another repository under the finger.
     */
    val repo: Repo? get() = repos.find { it.id == chosen } ?: repos.find { it.id == standIn } ?: repos.firstOrNull()
    private var chosen by mutableStateOf(saved.get<String>(CHOSEN))
    private var standIn by mutableStateOf<String?>(null)

    var status by mutableStateOf<Loaded<GitStatus>>(Loaded.Loading)
        private set
    val groups: FileGroups get() = fileGroups(status.valueOrNull() ?: GitStatus(emptyList()))

    var open by mutableStateOf<FileKey?>(null)
        private set
    var diff by mutableStateOf<Loaded<FileDiff>>(Loaded.Loading)
        private set

    val discarding = Discarding(link, viewModelScope, { repo?.id }, { groups })

    /** Why the last commit was refused, until it is tried again. */
    var refusal by mutableStateOf<GitRefusal?>(null)
        private set
    var committing by mutableStateOf(false)
        private set

    /** How many commits git has answered, whether it took them or not. */
    var answers by mutableIntStateOf(0)
        private set
    /** Who is writing the message. The Mac offers no agent that has something to do, so its name is kept here. */
    var writer by mutableStateOf<String?>(null)
        private set
    var refreshing by mutableStateOf(false)
        private set

    /** What came of the last thing that was asked for. */
    var note by mutableStateOf<Phrase?>(null)

    /** The messages that are being written, one for each repository. They outlive the process. */
    private val messages = mutableStateMapOf<String, String>().apply { putAll(saved.get<HashMap<String, String>>(MESSAGES).orEmpty()) }
    val message: String get() = messages[repo?.id].orEmpty()

    /** The diffs that were read, to have them while the Mac is away. */
    private val kept = object : LinkedHashMap<Pair<String, FileKey>, FileDiff>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<Pair<String, FileKey>, FileDiff>) = size > KEPT
    }
    private var following: String? = null

    /** What the person had open when the system ended the app: the repository, the path, and "staged" when it was that. */
    private var wasOpen: List<String>? = saved.get<ArrayList<String>>(OPEN)
    private var watch: Job? = null
    private var reading: Job? = null

    init {
        viewModelScope.launch {
            shown.read(link.repos) {
                known = it
                follow()
            }
        }
    }

    fun choose(id: String) {
        chosen = id
        saved[CHOSEN] = id
        follow()
    }

    /** Watches the status of [repo], when that is another one than before. */
    private fun follow() {
        val id = repo?.id
        if (id != null && id != chosen) standIn = id
        if (id == following) return
        following = id
        watch?.cancel()
        close()
        discarding.forget()
        refusal = null
        status = Loaded.Loading
        if (id == null) return
        wasOpen?.let { (repo, path, staged) -> if (repo == id) open(FileKey(path, staged == STAGED)) }
        wasOpen = null
        watch = viewModelScope.launch {
            shown.read(link.status(id)) { new ->
                status = new
                // While the files are not known nothing is asked about, and nothing is once they are known again.
                if (new is Loaded.Ready) discarding.filesChanged() else discarding.leaveIt()
                // Committed or taken back somewhere else.
                if (new is Loaded.Ready && groups.staged.isEmpty()) refusal = null
                if (new is Loaded.Ready) open?.let { key -> groups.follow(key)?.let(::read) ?: close() }
            }
        }
    }

    fun type(message: String) {
        note = null
        repo?.let { write(it.id, message) }
    }

    private fun write(id: String, message: String?) {
        if (message == null) messages.remove(id) else messages[id] = message
        saved[MESSAGES] = HashMap(messages)
    }

    /** The person did not choose what is open: it fills the room beside the list. */
    private var fills = false

    fun open(key: FileKey) {
        fills = false
        read(key)
    }

    /** Shows [key] beside the list, for as long as there is a list beside it. */
    fun fill(key: FileKey) {
        fills = true
        read(key)
    }

    /** The page has room for one thing now, which is what the person chose: the list, or a file. */
    fun narrow() {
        if (fills) close()
    }

    private fun read(key: FileKey) {
        val id = repo?.id ?: return
        val before = kept[id to key]
        // The same file again keeps its lines on the screen until the new ones are there.
        if (key.path != open?.path) diff = Loaded.Loading
        if (key != open && before != null) diff = Loaded.Ready(before)
        open = key
        saved[OPEN] = if (fills) null else arrayListOf(id, key.path, if (key.staged) STAGED else "")
        reading?.cancel()
        reading = viewModelScope.launch {
            link.diff(id, key.path, key.staged)
                .onSuccess {
                    kept[id to key] = it
                    diff = Loaded.Ready(it)
                }
                .onFailure { if (kept[id to key] == null) diff = Loaded.Failed(it.message.orEmpty()) }
        }
    }

    fun close() {
        reading?.cancel()
        open = null
        saved[OPEN] = null
    }

    fun refresh() {
        val id = repo?.id ?: return
        if (refreshing) return
        refreshing = true
        viewModelScope.launch {
            link.refresh(id).onFailure { note = notDone(it) }
            refreshing = false
        }
    }

    /** Stages the files that are not staged, and the other way round. */
    fun move(files: List<ChangedFile>) {
        val id = repo?.id ?: return
        val (staged, unstaged) = files.partition { it.staged }
        discarding.forget()
        viewModelScope.launch {
            if (unstaged.isNotEmpty()) link.stage(id, unstaged.map { it.path }).onFailure { note = notDone(it, R.string.link_may_be_done) }
            if (staged.isNotEmpty()) link.unstage(id, staged.map { it.path }).onFailure { note = notDone(it, R.string.link_may_be_done) }
        }
    }

    fun undoDiscard() {
        val count = discarding.last?.done?.discarded ?: return
        discarding.undo { note = Phrase { it.plural(R.plurals.discard_back, count, count) } }
    }

    fun commit() {
        val id = repo?.id ?: return
        val before = messages[id]
        val message = commitMessage(message) ?: return
        if (committing) return
        committing = true
        discarding.forget()
        viewModelScope.launch {
            link.commit(id, message.text)
                .onSuccess {
                    // What is typed meanwhile is for the next one.
                    if (messages[id] == before) write(id, null)
                    if (id == repo?.id) refusal = null
                    note = committed(it)
                }
                .onFailure {
                    val why = (it as? GitRefused)?.refusal
                    if (why == null) note = notDone(it, R.string.changes_may_be_committed) else if (id == repo?.id) refusal = why
                }
            committing = false
            answers++
        }
    }

    fun writeMessage() {
        val (id, agent) = repo?.let { it.id to it.agent.orEmpty() } ?: return
        if (writer != null) return
        writer = agent
        note = null
        val before = messages[id]
        viewModelScope.launch {
            link.writeMessage(id)
                // What the person typed meanwhile is not taken from them.
                .onSuccess { if (messages[id] == before) write(id, it) }
                .onFailure { note = notDone(it) }
            writer = null
        }
    }

    fun askToMend() {
        val repo = repo ?: return
        val refusal = refusal ?: return
        once.run(refusal) {
            link.askToMend(repo.id, refusal)
                .onSuccess { note = Phrase { words -> words.text(R.string.sent_to, repo.agent.orEmpty()) } }
                .onFailure { note = notSent(it) }
        }
    }

    private companion object {
        const val KEPT = 20
        const val CHOSEN = "chosen"
        const val MESSAGES = "messages"
        const val OPEN = "open"
        const val STAGED = "staged"
    }
}

private fun committed(done: CommitDone) =
    Phrase { it.plural(R.plurals.changes_committed, done.files, done.files, done.id) }
