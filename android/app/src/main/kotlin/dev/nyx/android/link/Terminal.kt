package dev.nyx.android.link

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient

/** What a pane shows. The colours are resolved by the app, which has its own set for each theme. */
@Serializable
data class TermScreen(
    val cols: Int,
    val rows: Int,
    /** At most [rows] lines, from the top. Rows below the last line are blank. */
    val lines: List<TermLine>,
    val cursor: TermCursor = TermCursor(),
    /** How many lines above the screen can still be read with [TerminalSession.history]. */
    val historySize: Int = 0,
    /**
     * The number of the first line of the screen, counting every line the pane ever printed. It grows as lines
     * leave the screen, also when the history is full and drops its oldest line for each new one.
     */
    val top: Long = historySize.toLong(),
    val revision: Long = 0,
)

/** [wrapped] means the line goes on in the next one, without a line break between them. */
@Serializable
data class TermLine(val runs: List<TermRun> = emptyList(), val wrapped: Boolean = false) {
    /** Made once: what is known of a line is looked up by the line, for each in view and in every frame. */
    @Transient
    private var hash = 0

    override fun hashCode(): Int {
        if (hash == 0) hash = 31 * runs.hashCode() + wrapped.hashCode()
        return hash
    }
}

/** Neighbouring cells that look the same. Each character of a [wide] run takes two cells. */
@Serializable
data class TermRun(
    val text: String,
    val fg: TermColor = TermColor.Default,
    val bg: TermColor = TermColor.Default,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val underline: Boolean = false,
    val dim: Boolean = false,
    val inverse: Boolean = false,
    val strike: Boolean = false,
    val wide: Boolean = false,
)

@Serializable
sealed interface TermColor {
    @Serializable
    @SerialName("default")
    data object Default : TermColor

    /** One of the sixteen colours of the theme: 0 to 7 normal, 8 to 15 bright. */
    @Serializable
    @SerialName("ansi")
    data class Ansi(val index: Int) : TermColor

    /** 0xRRGGBB. The other 240 of the 256 colours arrive like this too. */
    @Serializable
    @SerialName("rgb")
    data class Rgb(val value: Int) : TermColor
}

@Serializable
data class TermCursor(
    val row: Int = 0,
    val col: Int = 0,
    val shape: Shape = Shape.Block,
    val blinking: Boolean = true,
    val visible: Boolean = true,
) {
    @Serializable
    enum class Shape { Block, Bar, Underline }
}

/** A key by its name, or a single character that is pressed together with Ctrl or Alt. */
@Serializable
@JvmInline
value class TermKey(val name: String) {
    companion object {
        val Enter = TermKey("Enter")
        val Tab = TermKey("Tab")
        val Esc = TermKey("Esc")
        val Backspace = TermKey("Backspace")
        val Delete = TermKey("Delete")
        val Insert = TermKey("Insert")
        val Up = TermKey("Up")
        val Down = TermKey("Down")
        val Left = TermKey("Left")
        val Right = TermKey("Right")
        val Home = TermKey("Home")
        val End = TermKey("End")
        val PageUp = TermKey("PageUp")
        val PageDown = TermKey("PageDown")

        /** F1 to F12. */
        fun function(number: Int) = TermKey("F$number")

        /** One character, as it is typed without Ctrl or Alt. */
        fun character(text: String) = TermKey(text)
    }
}

@Serializable
sealed interface TermStatus {
    /** The first screen has not arrived. */
    @Serializable
    @SerialName("opening")
    data object Opening : TermStatus

    @Serializable
    @SerialName("live")
    data object Live : TermStatus

    /** The link is down. The last screen stays; [since] is when it was current, in Unix seconds. */
    @Serializable
    @SerialName("readOnly")
    data class ReadOnly(val since: Long? = null) : TermStatus

    /** The pane does not exist any more. */
    @Serializable
    @SerialName("closed")
    data object Closed : TermStatus

    /**
     * The shell ended right after it began. The pane stays with its last output until it is closed: NyX does not
     * start a shell again in the same pane.
     */
    @Serializable
    @SerialName("failed")
    data class Failed(val message: String) : TermStatus
}

@Serializable
sealed interface CloseAnswer {
    @Serializable
    @SerialName("closed")
    data object Closed : CloseAnswer

    /** Nothing was closed: something is still running, [command] if its name is known. */
    @Serializable
    @SerialName("running")
    data class Running(val command: String? = null) : CloseAnswer

    /** Nothing was closed: the Mac did not answer. */
    @Serializable
    @SerialName("unreachable")
    data object Unreachable : CloseAnswer
}
