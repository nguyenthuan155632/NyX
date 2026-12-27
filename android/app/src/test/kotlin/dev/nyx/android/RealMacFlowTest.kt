package dev.nyx.android

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.Pane
import dev.nyx.android.main.MainScreen
import dev.nyx.android.main.NoTerminalYet
import dev.nyx.android.main.PlainAgentScreen
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What the pages show while a real Mac is behind them, before it sent anything or when it has not all there is. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class RealMacFlowTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `no sample content passes for that of the Mac`() {
        val container = ApplicationProvider.getApplicationContext<NyxApplication>().container
        compose.setContent { NyxTheme(false) { MainScreen(container, "Studio", online = true) } }
        for (page in listOf("Changes", "Findings")) {
            compose.onNodeWithText(page).performClick()
            compose.onNodeWithText("api-server", substring = true).assertDoesNotExist()
            compose.onNodeWithText("login", substring = true).assertDoesNotExist()
        }
        assertEquals(emptyMap<Long, Any>(), container.asks.asks.value)
    }

    @Test
    fun `a pane has no terminal yet`() {
        compose.setContent {
            NyxTheme(false) { NoTerminalYet(Pane(7, "zsh", Pane.Kind.Shell, Pane.State.Idle), 0.dp, onBack = {}) }
        }
        compose.onNodeWithText("zsh").assertExists()
        compose.onNodeWithText("Not available from this Mac yet").assertExists()
    }

    @Test
    fun `the question of an agent is answered with a line of text`() {
        val pane = Pane(7, "claude", Pane.Kind.Agent, Pane.State.Waiting, question = "Delete the 3 old branches?")
        val answers = mutableListOf<String>()
        compose.setContent {
            NyxTheme(false) { PlainAgentScreen(pane, online = true, 0.dp, onBack = {}, onAnswer = { answers += it; Result.success(Unit) }) }
        }
        compose.onNodeWithText("Not available from this Mac yet").assertExists()
        compose.onNodeWithText("Delete the 3 old branches?").assertExists()
        compose.onNodeWithContentDescription("Send").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Type your answer").performTextInput("yes ")
        compose.onNodeWithContentDescription("Send").performClick()
        assertEquals(listOf("yes"), answers)
    }

    @Test
    fun `an answer that the Mac refuses stays in the field, with the reason`() {
        val pane = Pane(7, "claude", Pane.Kind.Agent, Pane.State.Waiting)
        val why = "Couldn’t send the answer: the agent waits for something that can only be answered in the terminal."
        compose.setContent {
            NyxTheme(false) { PlainAgentScreen(pane, online = true, 0.dp, onBack = {}, onAnswer = { Result.failure(Exception(why)) }) }
        }
        compose.onNodeWithContentDescription("Type your answer").performTextInput("the second one")
        compose.onNodeWithContentDescription("Send").performClick()
        compose.onNodeWithText(why).assertExists()
        compose.onNodeWithText("the second one").assertExists()
        compose.onNodeWithContentDescription("Send").assertIsEnabled()
    }
}
