package dev.nyx.android.settings

// What the key row page does to the row, and how a row is laid out. Pure functions over the list of keys.

/** More keys than this get too narrow to hit. */
const val MostKeys = 18

private const val PerLine = 7

/** How many keys stand side by side: seven, and more only once two lines of seven are full. */
fun keysPerLine(count: Int): Int = maxOf(PerLine, (count + 1) / 2)

/** The row as it is shown: one line, or two lines of the same width. */
fun keyLines(keys: List<Key>): List<List<Key>> = keys.chunked(keysPerLine(keys.size))

/** The keys that can still be added. */
fun keysToAdd(keys: List<Key>): List<Key> = Key.entries - keys.toSet()

fun List<Key>.withKey(key: Key): List<Key> = if (key in this || size >= MostKeys) this else this + key

/** Without [key]. The last key stays: an empty row could not be told from a broken one. */
fun List<Key>.withoutKey(key: Key): List<Key> = if (size <= 1) this else this - key

/** With [key] at [to], the others keeping their order. */
fun List<Key>.withKeyAt(key: Key, to: Int): List<Key> {
    if (key !in this) return this
    val rest = this - key
    val at = to.coerceIn(0, rest.size)
    return rest.take(at) + key + rest.drop(at)
}

/**
 * The place under a finger at [x], [y] on a row of [count] keys, where every key takes [cellWidth] by
 * [cellHeight] with its gap. A finger outside the row means the nearest place in it.
 */
fun slotAt(x: Float, y: Float, cellWidth: Float, cellHeight: Float, count: Int): Int {
    val perLine = keysPerLine(count)
    val lastLine = (count - 1) / perLine
    val line = (y / cellHeight).toInt().coerceIn(0, lastLine)
    val column = (x / cellWidth).toInt().coerceIn(0, perLine - 1)
    return (line * perLine + column).coerceAtMost(count - 1)
}
