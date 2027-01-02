package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import dev.nyx.android.link.pictures
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The agents of the Mac behind [link], which are not there either: each plays the conversation of the designs. */
class FakeAgentLink(
    private val scope: CoroutineScope,
    private val link: NyxLink,
    private val album: FakeAlbum = FakeAlbum(),
    /** Changes the workspace of the stand-in Mac when an agent is started here. */
    private val edit: ((Workspace) -> Workspace) -> Unit = {},
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : AgentLink {
    private val playing = mutableMapOf<Long, FakeAgentSession>()
    private var nextId = 7000L

    /** Everybody who reads the same agent sees the same play, as they would on a real Mac. */
    override fun open(pane: Long): AgentSession = playing.getOrPut(pane) {
        FakeAgentSession(
            scope = scope,
            first = link.workspace.value.scene(pane),
            linkState = link.state,
            onAnswer = { text -> scope.launch { link.answer(pane, text) } },
            onClosed = { playing.remove(pane) },
            now = now,
            commands = if (link.workspace.value.pane(pane)?.name == "codex") SampleCommands.codex else SampleCommands.all,
        )
    }.also {
        it.readers++
        firsts.remove(pane)?.let { text -> tell(pane, text) }
    }

    /** What an agent that was just started is told first, once somebody reads what it says. */
    private val firsts = mutableMapOf<Long, String>()

    /** One with "drop" in it is never told, as when the agent is not ready in time. */
    internal fun first(pane: Long, text: String) {
        if ("drop" !in text) firsts[pane] = text
    }

    private fun tell(pane: Long, text: String) = scope.launch {
        delay(FIRST_MS)
        playing[pane]?.reply(text)
    }

    override fun openSub(pane: Long, item: String): AgentSession = FakeSubSession(item, now())

    override suspend fun picture(pane: Long, item: String, picture: String, maxSide: Int, sub: String?): Loaded<PictureData> {
        delay(PICTURE_MS)
        album[picture]?.let { kept -> kept.bytes?.let { return Loaded.Ready(PictureData(it, kept.mime)) } }
        val ref = playing[pane]?.items?.value?.find { it.id == item }?.pictures?.find { it.id == picture }
        return if (ref == null) Loaded.Failed("This picture is gone.", gone = true) else Loaded.Ready(FakePictures.read(ref, maxSide))
    }

    /** The tab is there at once, and the agent in it after [START_MS]. */
    override suspend fun startLike(pane: Long): Long? {
        delay(FakeLink.CHANGE_MS)
        val like = link.workspace.value.pane(pane)
        if (like == null || !link.state.value.isUp) return null
        val new = nextId++
        edit { it.withTabLike(pane, Pane(new, "shell", Pane.Kind.Shell, Pane.State.Idle), id = nextId++) }
        scope.launch {
            delay(START_MS)
            edit { now -> now.changePane(new) { Pane(new, like.name, Pane.Kind.Agent, Pane.State.Idle, info = like.info?.copy(contextPct = null)) } }
        }
        return new
    }

    /** Whether the agent takes them: not while it asks something. */
    internal fun hand(pane: Long, text: String, pictures: List<PictureRef>, files: List<SentFile>): Boolean =
        playing[pane]?.hand(text, pictures, files) ?: true

    override fun answers(pane: Long): AskAnswers = playing[pane] ?: object : AskAnswers {
        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
    }

    companion object {
        private const val PICTURE_MS = 400L

        /** Until the program of a new agent runs. */
        const val START_MS = 1_500L

        /** From there to its first prompt. */
        const val FIRST_MS = 3_000L
    }
}

/** The scene that agrees with what the workspace says of the pane. */
private fun Workspace?.scene(pane: Long): FakeAgentSession.Scene {
    val found = this?.windows.orEmpty().flatMap { it.tabs }.flatMap { it.panes }.find { it.id == pane }
    return when (found?.state) {
        null -> FakeAgentSession.Scene.Unavailable
        Pane.State.Waiting -> if (found.hasDialog) FakeAgentSession.Scene.DialogOpen else FakeAgentSession.Scene.AsksPermission
        Pane.State.Working, Pane.State.Running -> FakeAgentSession.Scene.Working
        Pane.State.Finished -> FakeAgentSession.Scene.Finished
        Pane.State.Failed -> FakeAgentSession.Scene.Stopped
        Pane.State.Idle -> FakeAgentSession.Scene.NothingAsked
    }
}
