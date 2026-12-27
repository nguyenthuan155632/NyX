package dev.nyx.android.design

import android.view.View
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.runtime.CompositionLocalProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SheetTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `a second tap while the sheet slides away does nothing more`() {
        var sent = 0
        var gone = 0
        compose.setContent {
            NyxTheme { NyxSheet({ gone++ }) { close -> NyxButton("Send", { close { sent++ } }) } }
        }
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        val send = compose.onNodeWithText("Send")
        send.performSemanticsAction(SemanticsActions.OnClick)
        compose.mainClock.advanceTimeBy(60)
        send.performSemanticsAction(SemanticsActions.OnClick)
        compose.mainClock.advanceTimeBy(2_000)
        assertEquals(1, sent)
        assertEquals(1, gone)
    }

    @Test
    fun `its handle says what a tap on it does`() {
        var gone = 0
        compose.setContent { NyxTheme { NyxSheet({ gone++ }) { NyxButton("Send", {}) } } }
        compose.onNodeWithContentDescription("Close this sheet").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals(1, gone)
    }

    @Test
    fun `keys pressed before its field was tapped do nothing`() {
        var gone = 0
        lateinit var view: View
        compose.setContent {
            NyxTheme {
                NyxSheet({ gone++ }) {
                    view = LocalView.current
                    val typing = rememberTyping(resting = true)
                    Column(Modifier.restsHere(typing)) { NyxField("", {}, "Message", "", Modifier.typedInto(typing)) }
                }
            }
        }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Message").assertIsNotFocused()
        assertTrue("Android would give the next key to the handle", view.hasFocus())
        compose.onNode(isRoot() and hasAnyDescendant(hasContentDescription("Message"))).performKeyInput {
            listOf(Key.A, Key.Spacebar, Key.Enter, Key.Spacebar).forEach { pressKey(it) }
        }
        compose.waitForIdle()
        assertEquals(0, gone)
        compose.onNodeWithContentDescription("Message").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Message").assertIsFocused()
    }

    @Test
    fun `what a tap was for is done when the app is left while the sheet slides away, and not later`() {
        var sent = 0
        val page = object : LifecycleOwner {
            override val lifecycle = LifecycleRegistry(this)
        }
        page.lifecycle.currentState = Lifecycle.State.RESUMED
        compose.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides page) {
                NyxTheme { NyxSheet({}) { close -> NyxButton("Send", { close { sent++ } }) } }
            }
        }
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText("Send").performSemanticsAction(SemanticsActions.OnClick)
        compose.mainClock.advanceTimeByFrame()
        assertEquals(0, sent)
        compose.runOnUiThread { page.lifecycle.currentState = Lifecycle.State.CREATED }
        assertEquals(1, sent)
        compose.mainClock.advanceTimeBy(2_000)
        assertEquals(1, sent)
    }
}
