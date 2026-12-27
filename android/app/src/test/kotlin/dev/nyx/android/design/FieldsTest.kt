package dev.nyx.android.design

import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FieldsTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `what is typed goes behind a text that came back meanwhile`() {
        var text by mutableStateOf("")
        compose.setContent { NyxTheme { NyxField(text, { text = it }, "Label", "Hint") } }
        val field = compose.onNode(hasSetTextAction())
        field.performClick()
        field.performTextInput("since")
        compose.runOnIdle { text = "it came back $text" }
        field.performTextInput(" and more")
        compose.runOnIdle { assertEquals("it came back since and more", text) }
        field.assertTextEquals("it came back since and more")
    }

    /** As a keyboard for Vietnamese does it: each key changes the word that is being written. */
    @Test
    fun `a word is composed in the middle, also when the text around it changed before`() {
        var text by mutableStateOf("")
        lateinit var view: View
        compose.setContent {
            view = LocalView.current
            NyxTheme { NyxField(text, { text = it }, "Label", "Hint") }
        }
        compose.onNode(hasSetTextAction()).performClick()
        compose.runOnIdle { text = "đi nhé" }
        val keyboard = compose.runOnIdle { view.onCreateInputConnection(EditorInfo())!! }
        fun key(what: InputConnection.() -> Unit) {
            compose.runOnUiThread { keyboard.what() }
            compose.waitForIdle()
        }
        fun around() = compose.runOnIdle { "${keyboard.getTextBeforeCursor(99, 0)}|${keyboard.getTextAfterCursor(99, 0)}" }
        assertEquals("đi nhé|", around())
        key { setSelection(3, 3) }
        for (word in listOf("v", "vi", "vie", "viê", "viêt", "việt")) {
            key { setComposingText(word, 1) }
            assertEquals("đi $word|nhé", around())
        }
        key { commitText("việt ", 1) }
        assertEquals("đi việt |nhé", around())
        assertEquals("đi việt nhé", text)
        key { setComposingRegion(3, 7) }
        key { setComposingText("viết", 1) }
        key { finishComposingText() }
        assertEquals("đi viết| nhé", around())
        assertEquals("đi viết nhé", text)
    }
}
