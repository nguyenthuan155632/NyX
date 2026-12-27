package dev.nyx.android.terminal

import dev.nyx.android.link.TermKey
import dev.nyx.android.settings.Key
import org.junit.Assert.assertEquals
import org.junit.Test

class KeyActionTest {
    @Test
    fun `a sign types itself`() {
        for (key in Key.entries.filter { it.face.length == 1 && !it.isArrow && it != Key.Enter }) {
            assertEquals(KeyAction.Type(key.face), key.action)
        }
    }

    @Test
    fun `the named keys carry what is held with them`() {
        assertEquals(KeyAction.Press(TermKey.character("c"), ctrl = true), Key.CtrlC.action)
        assertEquals(KeyAction.Press(TermKey.Tab, shift = true), Key.ShiftTab.action)
        assertEquals(KeyAction.Press(TermKey.Enter), Key.Enter.action)
        assertEquals(KeyAction.Speak, Key.Mic.action)
    }

    @Test
    fun `only keys that move or delete repeat`() {
        val repeating = Key.entries.filter { (it.action as? KeyAction.Press)?.repeats == true }
        val moving = listOf(Key.Up, Key.Left, Key.Down, Key.Right, Key.PageUp, Key.PageDown, Key.Delete)
        assertEquals(moving.toSet(), repeating.toSet())
    }
}
