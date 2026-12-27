package dev.nyx.android.design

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
