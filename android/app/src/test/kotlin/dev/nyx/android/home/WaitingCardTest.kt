package dev.nyx.android.home

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nyx.android.agent.ask.TapGate
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.words.waitingPanes
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class WaitingCardTest {
    @get:Rule
    val compose = createComposeRule()

    private val approved = mutableListOf<String>()

    private val answers = object : AskAnswers {
        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit.also { approved += ask }
        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
    }

    @Test
    fun `a dialog in the terminal leads there, and nothing can be answered`() {
        val went = mutableListOf<String>()
        compose.setContent {
            NyxTheme(dark = false) {
                WaitingCard(SampleWorkspace.dialog(NOW).waitingPanes().single(), NOW, online = true, { went += "conversation" }, { went += "terminal" }, answers = answers)
            }
        }
        compose.onNodeWithText("A dialog is open in its terminal on the Mac").assertExists()
        for (none in listOf("Answer", "Approve", "Deny", "dialog open")) compose.onNodeWithText(none).assertDoesNotExist()
        compose.onNodeWithText("See terminal").performClick()
        compose.onNodeWithText("Open conversation").performClick()
        assertEquals(listOf("terminal", "conversation"), went)
    }

    @Test
    fun `a card that moves up under the finger takes no answer at first`() {
        val ask = SampleConversation.permission(NOW)
        val first = SampleWorkspace.waiting(NOW).waitingPanes().first()
        val waiting = first.copy(pane = first.pane.copy(ask = ask, question = ask.question))
        var place by mutableIntStateOf(1)
        compose.setContent {
            NyxTheme(dark = false) { WaitingCard(waiting, NOW, online = true, {}, {}, answers = answers, place = place) }
        }
        compose.mainClock.autoAdvance = false
        compose.mainClock.advanceTimeBy(TapGate.RISE_MS + 100)
        // The one above it has its answer, and the second tap of a finger was meant for that.
        place = 0
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithText("Approve").performClick()
        compose.mainClock.advanceTimeBy(TapGate.RISE_MS + 100)
        assertEquals(emptyList<String>(), approved)
        compose.onNodeWithText("Approve").performClick()
        compose.mainClock.advanceTimeBy(100)
        assertEquals(listOf(ask.id), approved)
    }
}
