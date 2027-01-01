package dev.nyx.android.link.fake

import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermShot
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import java.util.Locale

/** One pane of the [FakeTerminalLink]. */
internal class FakeSession(
    private val pane: Long,
    private val scope: CoroutineScope,
    private val link: NyxLink,
    private val shell: FakeShell,
    private val now: () -> Long,
    private val edit: ((Workspace) -> Workspace) -> Unit,
    private val nextPane: () -> Long,
) : TerminalSession {
    private val _status = MutableStateFlow<TermStatus>(TermStatus.Opening)
    override val status: StateFlow<TermStatus> = _status.asStateFlow()

    private val _screen = MutableStateFlow<TermScreen?>(null)
    override val screen: StateFlow<TermScreen?> = _screen.asStateFlow()

    private var job: Job? = null
    private var failure: String? = null
    private val live get() = _status.value == TermStatus.Live

    /** Follows the link and, for the server, prints. Runs until [close]. */
    fun look() {
        if (job?.isActive == true) return
        job = scope.launch {
            if (_screen.value == null) delay(OPEN_MS)
            show()
            launch {
                var lostAt: Long? = null
                combine(link.state, link.workspace) { state, workspace -> state.isUp to workspace }
                    .collect { (up, workspace) ->
                        lostAt = if (up) null else lostAt ?: now()
                        _status.value = when {
                            !up -> TermStatus.ReadOnly(lostAt)
                            workspace != null && workspace.pane(pane) == null -> TermStatus.Closed
                            else -> failure?.let(TermStatus::Failed) ?: TermStatus.Live
                        }
                    }
            }
            while (shell.printing) {
                delay(TICK_MS)
                if (live) {
                    shell.tick(clock())
                    show()
                }
            }
        }
    }

    override fun close() {
        job?.cancel()
        job = null
    }

    override suspend fun history(before: Long, count: Int): TermHistory {
        delay(HISTORY_MS)
        return shell.history(before, count)
    }

    override suspend fun picture(id: String, maxSide: Int): TermShot {
        delay(PICTURE_MS)
        val picture = SampleTerminal.pictures.find { it.id == id } ?: return TermShot.Failed("", gone = true)
        return TermShot.Ready(FakePictures.read(PictureRef(id, width = picture.width, height = picture.height), maxSide))
    }

    override fun type(text: String) = act { shell.type(text) }

    override fun paste(text: String) = act { shell.type(text.replace('\n', ' ')) }

    override fun key(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) = act {
        val wasPrinting = shell.printing
        when (shell.key(key, ctrl)) {
            FakeShell.Effect.None -> Unit
            FakeShell.Effect.Exit -> edit { it.without(pane) }
            FakeShell.Effect.Fail -> {
                failure = "The shell stopped with code 127."
                _status.value = TermStatus.Failed(failure.orEmpty())
            }
        }
        if (wasPrinting && !shell.printing) {
            edit { all -> all.changePane(pane) { it.copy(state = Pane.State.Idle, detail = null, since = null) } }
        }
    }

    override fun resize(cols: Int, rows: Int) {
        if (cols == shell.cols && rows == shell.rows) return
        shell.resize(cols, rows)
        if (_screen.value != null) show()
    }

    override fun split(right: Boolean) = act {
        val added = Pane(nextPane(), "shell", Pane.Kind.Shell, Pane.State.Idle)
        edit { it.split(pane, right, added) }
    }

    override suspend fun closePane(force: Boolean, listed: String?): CloseAnswer {
        if (!link.state.value.isUp) return CloseAnswer.Unreachable
        delay(ANSWER_MS)
        val running = link.workspace.value?.pane(pane)?.runningCommand()
        if (running != null && !allows(force, listed, listOf(running))) return CloseAnswer.Running(running, listedOf(listOf(running)))
        edit { it.without(pane) }
        return CloseAnswer.Closed
    }

    private fun act(change: () -> Unit) {
        if (!live) return
        change()
        show()
    }

    private fun show() {
        _screen.value = shell.screen(prompt = failure == null)
    }

    private fun clock(): String = now().let { seconds ->
        String.format(Locale.ROOT, "%02d:%02d:%02d", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
    }

    companion object {
        const val OPEN_MS = 500L
        const val TICK_MS = 900L
        const val HISTORY_MS = 60L
        const val PICTURE_MS = 400L
        const val ANSWER_MS = 200L
    }
}
