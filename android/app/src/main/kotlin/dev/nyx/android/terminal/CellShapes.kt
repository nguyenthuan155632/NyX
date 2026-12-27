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

    /** A line across the cell in [count] pieces, with half a gap at each end. */
    data class Dashes(val count: Int, val weight: Int, val upright: Boolean) : CellShape

    /** Corners in shares of the cell, one after the other: a [filled] area, or thin lines from each to the next. */
    data class Outline(val lines: List<List<Corner>>, val filled: Boolean) : CellShape

    data class Corner(val x: Float, val y: Float)

    /** Half of a disc as high as the cell, or its edge. Its flat side is at the left when it points [right]. */
    data class HalfDisc(val right: Boolean, val filled: Boolean) : CellShape
}

/** Frames, blocks, and the ends of the coloured parts of a prompt. */
fun cellShape(text: String): CellShape? {
    if (text.length != 1 || (text[0] !in '\u2500'..'\u259F' && text[0] !in '\uE0B0'..'\uE0BF')) return null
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
        '╼' to "0201", '╽' to "1020", '╾' to "0102", '╿' to "2010",
        // Of two weights.
        '┍' to "0210", '┎' to "0120", '┑' to "0012", '┒' to "0021",
        '┕' to "1200", '┖' to "2100", '┙' to "1002", '┚' to "2001",
        '┝' to "1210", '┞' to "2110", '┟' to "1120", '┠' to "2120", '┡' to "2210", '┢' to "1220",
        '┥' to "1012", '┦' to "2011", '┧' to "1021", '┨' to "2021", '┩' to "2012", '┪' to "1022",
        '┭' to "0112", '┮' to "0211", '┯' to "0212", '┰' to "0121", '┱' to "0122", '┲' to "0221",
        '┵' to "1102", '┶' to "1201", '┷' to "1202", '┸' to "2101", '┹' to "2102", '┺' to "2201",
        '┽' to "1112", '┾' to "1211", '┿' to "1212", '╀' to "2111", '╁' to "1121", '╂' to "2121",
        '╃' to "2112", '╄' to "2211", '╅' to "1122", '╆' to "1221", '╇' to "2212", '╈' to "1222",
        '╉' to "2122", '╊' to "2221",
        '╒' to "0310", '╓' to "0130", '╕' to "0013", '╖' to "0031",
        '╘' to "1300", '╙' to "3100", '╛' to "1003", '╜' to "3001",
        '╞' to "1310", '╟' to "3130", '╡' to "1013", '╢' to "3031",
        '╤' to "0313", '╥' to "0131", '╧' to "1303", '╨' to "3101", '╪' to "1313", '╫' to "3131",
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

    // Each is followed by the same in heavy.
    for ((char, count, upright) in listOf(
        Triple('┄', 3, false), Triple('┆', 3, true), Triple('┈', 4, false),
        Triple('┊', 4, true), Triple('╌', 2, false), Triple('╎', 2, true),
    )) {
        put(char, CellShape.Dashes(count, weight = 1, upright))
        put(char + 1, CellShape.Dashes(count, weight = 2, upright))
    }

    val topLeft = CellShape.Corner(0f, 0f)
    val topRight = CellShape.Corner(1f, 0f)
    val bottomLeft = CellShape.Corner(0f, 1f)
    val bottomRight = CellShape.Corner(1f, 1f)
    val middleLeft = CellShape.Corner(0f, 0.5f)
    val middleRight = CellShape.Corner(1f, 0.5f)
    fun area(char: Char, vararg corners: CellShape.Corner) = put(char, CellShape.Outline(listOf(corners.toList()), filled = true))
    fun lines(char: Char, vararg lines: List<CellShape.Corner>) = put(char, CellShape.Outline(lines.toList(), filled = false))

    val rising = listOf(bottomLeft, topRight)
    val falling = listOf(topLeft, bottomRight)
    lines('╱', rising)
    lines('╲', falling)
    lines('╳', rising, falling)

    area('\uE0B0', topLeft, middleRight, bottomLeft)
    lines('\uE0B1', listOf(topLeft, middleRight, bottomLeft))
    area('\uE0B2', topRight, middleLeft, bottomRight)
    lines('\uE0B3', listOf(topRight, middleLeft, bottomRight))
    put('\uE0B4', CellShape.HalfDisc(right = true, filled = true))
    put('\uE0B5', CellShape.HalfDisc(right = true, filled = false))
    put('\uE0B6', CellShape.HalfDisc(right = false, filled = true))
    put('\uE0B7', CellShape.HalfDisc(right = false, filled = false))
    area('\uE0B8', topLeft, bottomRight, bottomLeft)
    lines('\uE0B9', falling)
    area('\uE0BA', topRight, bottomRight, bottomLeft)
    lines('\uE0BB', rising)
    area('\uE0BC', topLeft, topRight, bottomLeft)
    lines('\uE0BD', rising)
    area('\uE0BE', topLeft, topRight, bottomRight)
    lines('\uE0BF', falling)
}
