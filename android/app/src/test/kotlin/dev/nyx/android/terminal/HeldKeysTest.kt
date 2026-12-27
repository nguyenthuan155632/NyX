package dev.nyx.android.terminal

import dev.nyx.android.link.TermKey
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class HeldKeysTest {
    private val words = phoneWords()
    private val none = HeldKeys()
    private fun letter(text: String, ctrl: Boolean = false, alt: Boolean = false) =
        Stroke.Press(TermKey.character(text), ctrl, alt)

    @Test
    fun `text without anything held stays one piece`() {
        assertEquals(listOf(Stroke.Text("ls -la")) to none, none.type("ls -la"))
    }

    @Test
    fun `ctrl takes the next character only`() {
        val (strokes, after) = none.tapCtrl(0).type("cd")
        assertEquals(listOf(letter("c", ctrl = true), Stroke.Text("d")), strokes)
        assertEquals(Hold.Off, after.ctrl)
    }

    @Test
    fun `a locked key takes every character until it is tapped again`() {
        val locked = none.tapCtrl(1_000).tapCtrl(1_200)
        assertEquals(Hold.Locked, locked.ctrl)
        val (strokes, after) = locked.type("ab")
        assertEquals(listOf(letter("a", ctrl = true), letter("b", ctrl = true)), strokes)
        assertEquals(Hold.Locked, after.ctrl)
        assertEquals(Hold.Off, after.tapCtrl(9_000).ctrl)
    }

    @Test
    fun `a slow second tap lets go`() {
        assertEquals(Hold.Off, none.tapAlt(1_000).tapAlt(2_000).alt)
    }

    @Test
    fun `a tap right after a key was used holds it again`() {
        val used = none.tapCtrl(1_000).used()
        assertEquals(Hold.Next, used.tapCtrl(1_100).ctrl)
    }

    @Test
    fun `ctrl and alt go together`() {
        val (strokes, after) = none.tapCtrl(0).tapAlt(1_000).type("x")
        assertEquals(listOf(letter("x", ctrl = true, alt = true)), strokes)
        assertEquals(false, after.any)
    }

    @Test
    fun `ctrl knows no capitals, alt does`() {
        assertEquals(listOf(letter("c", ctrl = true)), none.tapCtrl(0).type("C").first)
        assertEquals(listOf(letter("B", alt = true)), none.tapAlt(0).type("B").first)
    }

    @Test
    fun `line breaks and tabs become keys`() {
        val expected = listOf(
            Stroke.Text("a"),
            Stroke.Press(TermKey.Enter),
            Stroke.Text("b"),
            Stroke.Press(TermKey.Tab),
        )
        assertEquals(expected, none.type("a\r\nb\t").first)
    }

    @Test
    fun `a named key gets what is held and what the keyboard holds`() {
        assertEquals(
            Stroke.Press(TermKey.Left, ctrl = true, alt = false, shift = true),
            none.tapCtrl(0).press(TermKey.Left, shift = true),
        )
    }

    @Test
    fun `an emoji is one character`() {
        assertEquals(listOf(letter("🚀", alt = true), Stroke.Text("x")), none.tapAlt(0).type("🚀x").first)
    }

    @Test
    fun `the strip says what is held`() {
        assertNull(none.note(serverRuns = true, words))
        assertEquals("Ctrl is held for the next key. Tap C to stop the server.", none.tapCtrl(0).note(true, words))
        assertEquals("Alt is held for the next key.", none.tapAlt(0).note(true, words))
        assertEquals("Ctrl is locked. Tap it again to let go.", none.tapCtrl(0).tapCtrl(1).note(true, words))
        assertEquals("Alt is locked. Tap it again to let go.", none.tapAlt(0).tapAlt(1).note(false, words))
        val both = none.tapCtrl(0).tapCtrl(1).tapAlt(1_000).tapAlt(1_001)
        assertEquals("Ctrl and Alt are locked. Tap them again to let go.", both.note(false, words))
        assertEquals("Ctrl and Alt are held for the next key.", none.tapCtrl(0).tapAlt(1_000).note(false, words))
    }
}
