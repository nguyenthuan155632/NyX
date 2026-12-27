package dev.nyx.android.terminal.pictures

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.stringResource
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.agent.pictures.PictureViewer
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.TermShot
import dev.nyx.android.link.TerminalSession

/** The pictures of a terminal that were near when one was tapped, and that [first] one. */
class OpenedShots(val all: List<Placed>, val first: String)

/** Shows them with the screen for themselves. What the terminal has of them already stands in until they are read larger. */
@Composable
fun ShotViewer(opened: OpenedShots, session: TerminalSession, memory: ShotMemory, online: Boolean, onClose: () -> Unit) {
    val title = stringResource(R.string.terminal_picture)
    val shots = remember(opened) { opened.all.map { Shot("", PictureRef(it.id, title, width = it.width, height = it.height)) } }
    val pictures = remember(session, memory) { Larger(memory, PictureStore { _, id, side -> session.picture(id, side).loaded() }) }
    PictureViewer(shots, shots.find { it.ref.id == opened.first } ?: return, pictures, online, onClose)
}

private class Larger(private val memory: ShotMemory, private val store: Pictures) : Pictures by store {
    override fun kept(shot: Shot): ImageBitmap? = store.kept(shot) ?: memory[shot.ref.id]?.bitmap?.asImageBitmap()
}

private fun TermShot.loaded(): Loaded<PictureData> = when (this) {
    is TermShot.Ready -> Loaded.Ready(picture)
    is TermShot.Failed -> Loaded.Failed(message)
}
