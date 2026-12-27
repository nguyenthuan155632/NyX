package dev.nyx.android.design

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.semantics.SemanticsActions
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
}
