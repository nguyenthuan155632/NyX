package dev.nyx.android.terminal

import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.TermKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Does what keyboards do, as far as that is known without one. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TerminalInputConnectionTest {
    private val sent = mutableListOf<String>()
    private var ctrl = false
    private var restarts = 0

    private val sink = object : KeySink {
        override fun type(text: String): Boolean {
            sent += if (ctrl) "Ctrl-$text" else text
            return ctrl.also { ctrl = false }
        }

        override fun press(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) {
            sent += "<${key.name}>"
        }

        override fun paste() {
            sent += "<paste>"
        }
    }
    private val composer = Composer()
    private val keyboard = TerminalInputConnection(
        View(ApplicationProvider.getApplicationContext()),
        composer,
        { sink },
    ) {
        composer.finish()
        restarts++
    }

    @Test
    fun `a word built from several keys arrives once`() {
        keyboard.setComposingText("d", 1)
        keyboard.setComposingText("đ", 1)
        keyboard.setComposingText("đi", 1)
        assertEquals("the keyboard sees the word it holds", "đi", keyboard.getTextBeforeCursor(10, 0).toString())
        keyboard.commitText("đi", 1)
        keyboard.commitText(" ", 1)
        assertEquals(listOf("d", "<Backspace>", "đ", "i", " "), sent)
        assertEquals("", keyboard.getTextBeforeCursor(10, 0).toString())
    }

    @Test
    fun `Return after an open word does not type it again`() {
        keyboard.setComposingText("ls", 1)
        keyboard.finishComposingText()
        keyboard.performEditorAction(EditorInfo.IME_ACTION_NONE)
        assertEquals(listOf("ls", "<Enter>"), sent)
    }

    @Test
    fun `deleting without an open word is Backspace`() {
        keyboard.deleteSurroundingText(2, 0)
        assertEquals(listOf("<Backspace>", "<Backspace>"), sent)
    }

    @Test
    fun `a letter that ctrl took is not kept by the keyboard`() {
        ctrl = true
        keyboard.setComposingText("c", 1)
        assertEquals(listOf("Ctrl-c"), sent)
        assertEquals(1, restarts)
        assertEquals("nothing is left to open again", "", keyboard.getTextBeforeCursor(10, 0).toString())
    }

    @Test
    fun `a keyboard that asks what the field holds is told the open word only`() {
        fun held() = keyboard.getExtractedText(ExtractedTextRequest(), 0).text.toString()
        keyboard.setComposingText("ti", 1)
        assertEquals("ti", held())
        keyboard.commitText("ti", 1)
        assertEquals("", held())
    }

    @Test
    fun `a word that another key ended is not opened again`() {
        keyboard.setComposingText("ec", 1)
        assertEquals(true, keyboard.forget())
        assertEquals("", keyboard.getExtractedText(null, 0).text.toString())
        keyboard.setComposingText("a", 1)
        assertEquals(listOf("ec", "a"), sent)
        keyboard.commitText("a", 1)
        assertEquals(false, keyboard.forget())
    }

    @Test
    fun `paste from the menu of the keyboard`() {
        keyboard.performContextMenuAction(android.R.id.paste)
        assertEquals(listOf("<paste>"), sent)
    }

    @Test
    fun `keys of an attached keyboard`() {
        fun stroke(code: Int, meta: Int = 0) = hardwareStroke(code, meta) { state ->
            when {
                code != KeyEvent.KEYCODE_C -> 0
                state and KeyEvent.META_SHIFT_ON != 0 -> 'C'.code
                else -> 'c'.code
            }
        }
        assertEquals(Stroke.Text("c"), stroke(KeyEvent.KEYCODE_C))
        assertEquals(Stroke.Text("C"), stroke(KeyEvent.KEYCODE_C, KeyEvent.META_SHIFT_ON))
        assertEquals(
            Stroke.Press(TermKey.character("c"), ctrl = true),
            stroke(KeyEvent.KEYCODE_C, KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON),
        )
        assertEquals(Stroke.Press(TermKey.Up, shift = true), stroke(KeyEvent.KEYCODE_DPAD_UP, KeyEvent.META_SHIFT_ON))
        assertEquals(Stroke.Press(TermKey.function(5)), stroke(KeyEvent.KEYCODE_F5))
        assertNull("Back leaves the screen", stroke(KeyEvent.KEYCODE_BACK))
    }
}
