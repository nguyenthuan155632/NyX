package dev.nyx.android.attach

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Tone
import dev.nyx.android.link.NotTaken.Why

/** What can be done about what did not get through. */
class NoteActions(
    val again: () -> Unit,
    val openTerminal: () -> Unit,
    val sendAfterAnswer: () -> Unit,
    val stop: () -> Unit,
    val takeLeft: () -> Unit = {},
    val knowsGone: () -> Unit = {},
)

/** What the page says over the field about the pictures and files. At most one thing, the one that matters most. */
internal sealed interface Note {
    /** The agent asks something, and a file cannot be the answer. */
    data object Asks : Note
    data object AfterAnswer : Note
    data object Uploading : Note
    data object Handing : Note
    data object Waiting : Note
    data object TooMany : Note

    /** It may be in the prompt. The Mac says in [message] what happened. */
    data class MayBeThere(val message: String) : Note
    data class Failed(val message: String, val again: Boolean) : Note

    /** They went with the app when the system ended it. */
    data object Gone : Note

    /** NyX was started again before it was sent. */
    data class Restarted(val left: Left) : Note
}

internal fun noteOf(stage: Outgoing.Stage, problem: Problem?, pictures: List<Attached>, tooMany: Boolean = false, left: Left? = null, gone: Boolean = false): Note? {
    val failed = pictures.firstNotNullOfOrNull { picture -> (picture.state as? Attached.State.Failed)?.let { Note.Failed(it.message, picture.again) } }
    return when {
        left != null -> Note.Restarted(left)
        gone -> Note.Gone
        stage == Outgoing.Stage.AfterAnswer -> Note.AfterAnswer
        stage == Outgoing.Stage.Handing -> Note.Handing
        problem?.why == Why.Asks -> Note.Asks
        problem?.why == Why.MayBeThere -> Note.MayBeThere(problem.message)
        // The button to send is there for another try.
        problem != null -> Note.Failed(problem.message, again = false)
        failed != null -> failed
        pictures.any { it.state == Attached.State.Waiting } -> Note.Waiting
        stage == Outgoing.Stage.Uploading -> Note.Uploading
        tooMany -> Note.TooMany
        else -> null
    }
}

@Composable
internal fun AttachNote(note: Note, actions: NoteActions, modifier: Modifier = Modifier) = when (note) {
    Note.Asks -> Line(R.string.attach_asks, Glyphs.QuestionThin, Tone.Problem, modifier, R.string.attach_after_answer, actions.sendAfterAnswer)
    Note.AfterAnswer -> Line(R.string.attach_goes_after, Glyphs.Clock, Tone.Accent, modifier, R.string.cancel, actions.stop)
    Note.Uploading -> Line(R.string.attach_goes_soon, Glyphs.Clock, Tone.Accent, modifier, R.string.cancel, actions.stop)
    Note.Handing -> Line(R.string.attach_handing, Glyphs.Clock, Tone.Accent, modifier)
    Note.Waiting -> Line(R.string.attach_offline, Glyphs.Offline, Tone.Problem, modifier)
    Note.TooMany -> Line(R.string.attach_too_many, Glyphs.Picture, Tone.Accent, modifier)
    Note.Gone -> Line(R.string.attach_not_here, Glyphs.Risk, Tone.Problem, modifier, R.string.close, actions.knowsGone)
    is Note.MayBeThere -> Banner(
        stringResource(R.string.attach_may_be_there, note.message),
        Glyphs.Risk,
        Tone.Problem,
        modifier,
        stringResource(R.string.attach_open_terminal),
        actions.openTerminal,
    )
    is Note.Restarted -> Banner(
        when {
            note.left.text.isEmpty() -> stringResource(R.string.attach_left_files)
            note.left.files -> stringResource(R.string.attach_left_both, note.left.text.shortened())
            else -> stringResource(R.string.attach_left_text, note.left.text.shortened())
        },
        Glyphs.Risk,
        Tone.Problem,
        modifier,
        stringResource(if (note.left.text.isEmpty()) R.string.close else R.string.attach_left_take),
        actions.takeLeft,
    )
    is Note.Failed -> Banner(
        note.message,
        Glyphs.Risk,
        Tone.Problem,
        modifier,
        if (note.again) stringResource(R.string.try_again) else null,
        actions.again,
    )
}

@Composable
private fun Line(text: Int, glyph: Glyph, tone: Tone, modifier: Modifier, action: Int? = null, onAction: () -> Unit = {}) =
    Banner(stringResource(text), glyph, tone, modifier, action?.let { stringResource(it) }, onAction)

/** Enough of a text to know it again. */
private fun String.shortened(): String = replace('\n', ' ').let { if (it.length <= SHOWN) it else it.take(SHOWN).trimEnd() + "…" }

private const val SHOWN = 80
