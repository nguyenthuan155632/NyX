package dev.nyx.android.design

import android.view.View
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A page with Back, then a field that sends, then something that is not around the field. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class RestingTest {
    @get:Rule
    val compose = createComposeRule()

    private val turning = StateRestorationTester(compose)
    private var there by mutableStateOf(true)
    private var enabled by mutableStateOf(true)
    private var left = 0
    private lateinit var view: View
    private lateinit var typing: Typing

    private fun show() {
        turning.setContent {
            view = LocalView.current
            typing = rememberTyping()
            NyxTheme {
                Column {
                    Column(Modifier.restsHere(typing)) {
                        Text("Back", Modifier.size(48.dp).clickable { left++ })
                        if (there) NyxField("", {}, "Message", "", Modifier.typedInto(typing, enabled), enabled = enabled)
                    }
                    NyxField("", {}, "Search", "")
                }
            }
        }
        field().performClick()
        compose.waitForIdle()
        field().assertIsFocused()
    }

    private fun field() = compose.onNodeWithContentDescription("Message")

    private fun press(keys: List<Key>) {
        compose.onNode(isRoot()).performKeyInput { keys.forEach { pressKey(it) } }
        compose.waitForIdle()
    }

    private fun doesNothing() {
        compose.waitForIdle()
        assertTrue("Android would give the next key to Back", view.hasFocus())
        press(listOf(Key.Enter, Key.Spacebar, Key.Enter, Key.Spacebar))
        assertEquals(0, left)
    }

    @Test
    fun `the keys after a field that has gone do nothing`() {
        show()
        there = false
        doesNothing()
    }

    @Test
    fun `nor do those after one that takes no more, and it is typed into again after a tap`() {
        show()
        enabled = false
        doesNothing()
        enabled = true
        compose.waitForIdle()
        field().assertIsNotFocused()
        field().performClick()
        compose.waitForIdle()
        field().assertIsFocused()
    }

    @Test
    fun `nor those after the keyboard was put away, or the screen was turned then`() {
        show()
        compose.runOnUiThread { typing.putAway() }
        doesNothing()
        turning.emulateSavedInstanceStateRestore()
        doesNothing()
    }

    @Test
    fun `a screen turned while somebody types gives no key to Back`() {
        show()
        turning.emulateSavedInstanceStateRestore()
        doesNothing()
        field().assertIsNotFocused()
    }

    @Test
    fun `Tab leads out of the field with the first press`() {
        show()
        press(listOf(Key.Tab))
        field().assertIsNotFocused()
        compose.onNodeWithContentDescription("Search").assertIsFocused()
    }
}
