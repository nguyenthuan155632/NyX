package dev.nyx.android.settings

import dev.nyx.android.settings.Key.Alt
import dev.nyx.android.settings.Key.Ctrl
import dev.nyx.android.settings.Key.Esc
import dev.nyx.android.settings.Key.Tab
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyRowEditingTest {
    private val row = listOf(Esc, Tab, Ctrl)

    @Test
    fun `the standard row is two lines of seven`() {
        val lines = keyLines(Key.Standard)
        assertEquals(listOf(7, 7), lines.map { it.size })
        assertEquals("Esc Tab Ctrl Alt ↑ Paste Speak", lines[0].joinToString(" ") { it.face })
        assertEquals("| / ~ ← ↓ → -", lines[1].joinToString(" ") { it.face })
    }

    @Test
    fun `there are never more than two lines`() {
        for (count in 1..MostKeys) assertTrue("$count", keyLines(Key.entries.take(count)).size <= 2)
        assertEquals(listOf(8, 7), keyLines(Key.entries.take(15)).map { it.size })
        assertEquals(listOf(5), keyLines(Key.entries.take(5)).map { it.size })
    }

    @Test
    fun `a key moves and the others keep their order`() {
        assertEquals(listOf(Tab, Ctrl, Esc), row.withKeyAt(Esc, 2))
        assertEquals(listOf(Ctrl, Esc, Tab), row.withKeyAt(Ctrl, 0))
        assertEquals(listOf(Tab, Ctrl, Esc), row.withKeyAt(Esc, 99))
        assertEquals(row, row.withKeyAt(Tab, 1))
        assertEquals(row, row.withKeyAt(Alt, 0))
    }

    @Test
    fun `a key is added once, at the end, while there is room`() {
        assertEquals(row + Alt, row.withKey(Alt))
        assertEquals(row, row.withKey(Tab))
        val full = Key.entries.take(MostKeys)
        assertEquals(full, full.withKey(Key.Backslash))
    }

    @Test
    fun `a key taken out can be added again, and the last one stays`() {
        val less = row.withoutKey(Tab)
        assertEquals(listOf(Esc, Ctrl), less)
        assertTrue(Tab in keysToAdd(less))
        assertFalse(Esc in keysToAdd(less))
        assertEquals(listOf(Esc), listOf(Esc).withoutKey(Esc))
    }

    @Test
    fun `the design offers these keys to add`() {
        val offered = keysToAdd(Key.Standard).joinToString(" ") { it.face }
        assertEquals("Ctrl C Ctrl D Ctrl R Shift Tab Home End Page up Page down ` _ & $ { } \\ * > ↵ Delete", offered)
    }

    @Test
    fun `a finger finds its place, also outside the row`() {
        assertEquals(0, slotAt(5f, 5f, 50f, 50f, 14))
        assertEquals(6, slotAt(340f, 5f, 50f, 50f, 14))
        assertEquals(7, slotAt(5f, 60f, 50f, 50f, 14))
        assertEquals(13, slotAt(900f, 900f, 50f, 50f, 14))
        assertEquals(0, slotAt(-20f, -20f, 50f, 50f, 14))
        // The second line of nine keys is short: its last key is the nearest.
        assertEquals(8, slotAt(340f, 60f, 50f, 50f, 9))
    }
}
