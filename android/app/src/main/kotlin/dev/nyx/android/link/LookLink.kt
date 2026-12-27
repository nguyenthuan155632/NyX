package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** Pictures of what is on the Mac, and what something there shows of its own accord. */
interface LookLink {
    /** What can be looked at now. A private page is never among it. */
    suspend fun targets(): Result<List<LookOffer>>

    /** One picture, with a longest side of [maxSide] pixels. */
    suspend fun shot(target: LookTarget, maxSide: Int): Result<LookShot>

    /**
     * Pictures of [target] for as long as this is collected: one at once, and another when it looks different, at
     * most one in [everyMs]. Who is slow gets the newest only. At most [MOST_WATCHED] are watched, others wait.
     */
    fun watch(target: LookTarget, maxSide: Int, everyMs: Long): Flow<LookNews>

    /** Asks anew for what is watched, after the Mac said no. */
    fun again(target: LookTarget)

    /** Does something to a web page. Why not, if not, is in the words of the Mac. */
    suspend fun act(target: LookTarget, act: LookAct): Result<Unit>

    /** What was sent to this phone, the newest first. */
    val notes: StateFlow<List<PhoneNote>>

    /** [note] is the id of the note. */
    suspend fun notePicture(note: Long, maxSide: Int): Loaded<PictureData>

    /** Has the Mac forget all notes. */
    suspend fun clearNotes(): Result<Unit>

    companion object {
        const val MOST_WATCHED = 2
    }
}

/** Something on the Mac that can be looked at. [id] is that of the pane, the window or the screen. */
@Serializable
data class LookTarget(@SerialName("type") val kind: Kind, val id: Long) {
    @Serializable
    enum class Kind {
        @SerialName("pane")
        Pane,

        @SerialName("window")
        Window,

        @SerialName("screen")
        Screen,
    }
}

/** One of the things to look at. [name] is what a person knows it by. */
data class LookOffer(
    val target: LookTarget,
    val name: String,
    /** Only a web page can be tapped. */
    val isWeb: Boolean = false,
    /** Of a screen, in pixels. */
    val width: Int? = null,
    val height: Int? = null,
    /** Of a page, when the Mac tells it. */
    val address: String? = null,
)

/** A picture of a target. [width] and [height] are its own. */
class LookShot(val picture: PictureData, val width: Int, val height: Int)

/** What comes while something is watched. */
sealed interface LookNews {
    /** Nothing came yet. */
    data object Waiting : LookNews

    class Shot(val shot: LookShot) : LookNews

    /** There is no picture now. [message] is what the Mac says, and mostly what to do about it. */
    data class Refused(val message: String) : LookNews

    /** The connection is gone. Pictures come again when it is back. */
    data object Lost : LookNews
}

/** Places and ways are parts of the picture: 1 is all of its width, or of its height. */
sealed interface LookAct {
    data class Tap(val x: Float, val y: Float) : LookAct

    /** To the right and down, or back when less than 0. */
    data class Scroll(val dx: Float, val dy: Float) : LookAct
    data class Text(val text: String) : LookAct
    data class Press(val key: LookKey) : LookAct
    data class Go(val way: LookWay) : LookAct
}

/** The [rest] of a [LookAct.Text] did not get into the page, as far as anybody knows. The [message] is for the person. */
class Untyped(message: String, val rest: String) : Exception(message)

@Serializable
enum class LookKey { Enter, Backspace, Tab, Esc, Up, Down, Left, Right }

@Serializable
enum class LookWay {
    @SerialName("back")
    Back,

    @SerialName("forward")
    Forward,

    @SerialName("reload")
    Reload,
}

/** What an agent or a script on the Mac shows the phone. [id] is higher for a later one. */
@Serializable
data class PhoneNote(
    val id: Long,
    val title: ShownText,
    val text: ShownText? = null,
    /** Where it comes from. */
    val pane: Long? = null,
    /** In Unix seconds. */
    val at: Long = 0,
    /** Null when it has no picture. */
    val picture: Size? = null,
) {
    @Serializable
    data class Size(val width: Int, val height: Int)
}

/** With [note], the newest first. One that was there already, by its id, is replaced. */
fun List<PhoneNote>.with(note: PhoneNote): List<PhoneNote> =
    (filterNot { it.id == note.id } + note).sortedByDescending { it.id }.take(MOST_NOTES)

/** As many as the Mac keeps. */
private const val MOST_NOTES = 20
