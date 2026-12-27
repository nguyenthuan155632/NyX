package dev.nyx.android.link

import kotlinx.serialization.Serializable

/**
 * A picture that a program drew among the text of a terminal, and the box of cells it has. The box can begin above
 * the lines it is told with, and end below them. The picture itself is read with [TerminalSession.picture].
 */
@Serializable
data class TermPicture(
    /** The same for the same pixels, and never for others. */
    val id: String,
    /** Counted from the first line that comes with it. Less than 0 is above that. */
    val row: Int,
    val col: Int,
    val rows: Int,
    val cols: Int,
    /** In pixels. */
    val width: Int,
    val height: Int,
    /** What is higher is drawn over what is lower. Less than 0 is under the text. */
    val z: Int = 0,
    /** It is pulled to fill its box. Otherwise it keeps its shape, in the middle of it. */
    val fill: Boolean = false,
    /** The only cells where it shows. Null is all of its box. */
    val clip: TermClip? = null,
)

/** Some cells, counted as in [TermPicture]. */
@Serializable
data class TermClip(val row: Int, val col: Int, val rows: Int, val cols: Int)

/** There were [count] pictures too many to be told of. The first of them shows at this cell. */
@Serializable
data class TermLeftOut(val count: Int, val row: Int, val col: Int)

/** What came of asking for a picture of a terminal. */
sealed interface TermShot {
    class Ready(val picture: PictureData) : TermShot

    /** [message] is a sentence for the person. When it is [gone], the terminal does not have it any more. */
    class Failed(val message: String, val gone: Boolean = false) : TermShot
}

/** Lines above a screen, the oldest first, and the pictures in them. [first] is the number of the first line. */
@Serializable
data class TermHistory(
    val first: Long,
    val lines: List<TermLine> = emptyList(),
    val pictures: List<TermPicture> = emptyList(),
    val picturesLeftOut: TermLeftOut? = null,
)
