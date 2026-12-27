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
import dev.nyx.android.link.pictures
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The agents of the Mac behind [link], which are not there either: each plays the conversation of the designs. */
class FakeAgentLink(
    private val scope: CoroutineScope,
    private val link: NyxLink,
    private val album: FakeAlbum = FakeAlbum(),
    private val now: () -> Long = { System.currentTimeMillis() / 1000 },
) : AgentLink {
    private val playing = mutableMapOf<Long, FakeAgentSession>()

    /** Everybody who reads the same agent sees the same play, as they would on a real Mac. */
    override fun open(pane: Long): AgentSession = playing.getOrPut(pane) {
        FakeAgentSession(
            scope = scope,
            first = link.workspace.value.scene(pane),
            linkState = link.state,
            onAnswer = { text -> scope.launch { link.answer(pane, text) } },
            onClosed = { playing.remove(pane) },
            now = now,
        )
    }.also { it.readers++ }

    override fun openSub(pane: Long, item: String): AgentSession = FakeSubSession(item, now())

    override suspend fun picture(pane: Long, item: String, picture: String, maxSide: Int, sub: String?): Loaded<PictureData> {
        delay(PICTURE_MS)
        album[picture]?.let { kept -> kept.bytes?.let { return Loaded.Ready(PictureData(it, kept.mime)) } }
        val ref = playing[pane]?.items?.value?.find { it.id == item }?.pictures?.find { it.id == picture }
        return if (ref == null) Loaded.Failed("This picture is gone.") else Loaded.Ready(FakePictures.read(ref, maxSide))
    }

    /** Whether the agent takes them: not while it asks something. */
    internal fun hand(pane: Long, text: String, pictures: List<PictureRef>, files: List<SentFile>): Boolean =
        playing[pane]?.hand(text, pictures, files) ?: true

    override fun answers(pane: Long): AskAnswers = playing[pane] ?: object : AskAnswers {
        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
    }

    private companion object {
        const val PICTURE_MS = 400L
    }
}

/** The scene that agrees with what the workspace says of the pane. */
private fun Workspace?.scene(pane: Long): FakeAgentSession.Scene {
    val found = this?.windows.orEmpty().flatMap { it.tabs }.flatMap { it.panes }.find { it.id == pane }
    return when (found?.state) {
        null -> FakeAgentSession.Scene.Unavailable
        Pane.State.Waiting -> FakeAgentSession.Scene.AsksPermission
        Pane.State.Working, Pane.State.Running -> FakeAgentSession.Scene.Working
        Pane.State.Finished -> FakeAgentSession.Scene.Finished
        Pane.State.Failed -> FakeAgentSession.Scene.Stopped
        Pane.State.Idle -> FakeAgentSession.Scene.NothingAsked
    }
}
