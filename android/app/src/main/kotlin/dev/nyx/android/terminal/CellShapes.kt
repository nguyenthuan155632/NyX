package dev.nyx.android.terminal

/**
 * Characters that are drawn instead of taken from the font: frames and blocks have to touch the cells around
 * them, and the lines of the terminal are higher than the font.
 */
sealed interface CellShape {
    /** Lines from the middle of the cell to its edges: 0 none, 1 light, 2 heavy, 3 double. */
    data class Arms(val up: Int, val right: Int, val down: Int, val left: Int, val round: Boolean = false) : CellShape

    /** Filled parts, in shares of the cell. */
    data class Blocks(val parts: List<Part>, val alpha: Float = 1f) : CellShape

    data class Part(val left: Float, val top: Float, val right: Float, val bottom: Float)
}

fun cellShape(text: String): CellShape? {
    if (text.length != 1 || text[0] !in '\u2500'..'\u259F') return null
    return Shapes[text[0]]
}

private val Shapes: Map<Char, CellShape> = buildMap {
    fun arms(round: Boolean, vararg all: Pair<Char, String>) {
        for ((char, arms) in all) {
            val (up, right, down, left) = arms.map(Char::digitToInt)
            put(char, CellShape.Arms(up, right, down, left, round))
        }
    }
    // Up, right, down, left.
    arms(
        round = false,
        '─' to "0101", '│' to "1010", '┌' to "0110", '┐' to "0011", '└' to "1100", '┘' to "1001",
        '├' to "1110", '┤' to "1011", '┬' to "0111", '┴' to "1101", '┼' to "1111",
        '━' to "0202", '┃' to "2020", '┏' to "0220", '┓' to "0022", '┗' to "2200", '┛' to "2002",
        '┣' to "2220", '┫' to "2022", '┳' to "0222", '┻' to "2202", '╋' to "2222",
        '═' to "0303", '║' to "3030", '╔' to "0330", '╗' to "0033", '╚' to "3300", '╝' to "3003",
        '╠' to "3330", '╣' to "3033", '╦' to "0333", '╩' to "3303", '╬' to "3333",
        '╴' to "0001", '╵' to "1000", '╶' to "0100", '╷' to "0010",
        '╸' to "0002", '╹' to "2000", '╺' to "0200", '╻' to "0020",
    )
    arms(round = true, '╭' to "0110", '╮' to "0011", '╰' to "1100", '╯' to "1001")

    fun blocks(char: Char, vararg parts: CellShape.Part, alpha: Float = 1f) =
        put(char, CellShape.Blocks(parts.toList(), alpha))

    val upperLeft = CellShape.Part(0f, 0f, 0.5f, 0.5f)
    val upperRight = CellShape.Part(0.5f, 0f, 1f, 0.5f)
    val lowerLeft = CellShape.Part(0f, 0.5f, 0.5f, 1f)
    val lowerRight = CellShape.Part(0.5f, 0.5f, 1f, 1f)
    val upper = CellShape.Part(0f, 0f, 1f, 0.5f)
    val lower = CellShape.Part(0f, 0.5f, 1f, 1f)
    val left = CellShape.Part(0f, 0f, 0.5f, 1f)
    val right = CellShape.Part(0.5f, 0f, 1f, 1f)
    val all = CellShape.Part(0f, 0f, 1f, 1f)

    blocks('▀', upper)
    // ▁ to █ fill the cell from below, ▉ to ▏ from the left.
    for (eighth in 1..8) blocks('\u2580' + eighth, CellShape.Part(0f, 1 - eighth / 8f, 1f, 1f))
    for (eighth in 1..7) blocks('\u2590' - eighth, CellShape.Part(0f, 0f, eighth / 8f, 1f))
    blocks('▐', right)
    blocks('░', all, alpha = 0.25f)
    blocks('▒', all, alpha = 0.5f)
    blocks('▓', all, alpha = 0.75f)
    blocks('▔', CellShape.Part(0f, 0f, 1f, 0.125f))
    blocks('▕', CellShape.Part(0.875f, 0f, 1f, 1f))
    blocks('▖', lowerLeft)
    blocks('▗', lowerRight)
    blocks('▘', upperLeft)
    blocks('▙', left, lowerRight)
    blocks('▚', upperLeft, lowerRight)
    blocks('▛', left, upperRight)
    blocks('▜', upper, lowerRight)
    blocks('▝', upperRight)
    blocks('▞', upperRight, lowerLeft)
    blocks('▟', right, lowerLeft)
}
