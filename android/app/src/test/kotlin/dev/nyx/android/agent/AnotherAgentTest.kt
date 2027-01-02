package dev.nyx.android.agent

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.FakeAgentLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.SampleCommands
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.panes
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.settle
import dev.nyx.android.screens.show
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** One agent ends and another one starts in the same pane, while its conversation is open. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class AnotherAgentTest {
    @get:Rule
    val compose = createComposeRule()

    private var offered = SampleCommands.codex
    private var asked = 0
    private val quiet = SampleWorkspace.quiet(SINCE)
    private val pane = quiet.panes().first { it.kind == Pane.Kind.Agent }.id
    private var workspace by mutableStateOf(with("codex"))

    private fun with(name: String, kind: Pane.Kind = Pane.Kind.Agent): Workspace = quiet.copy(
        windows = quiet.windows.map { window ->
            window.copy(tabs = window.tabs.map { tab -> tab.copy(panes = tab.panes.map { if (it.id == pane) it.copy(name = name, kind = kind) else it }) })
        },
    )

    private val scope = CoroutineScope(Dispatchers.Main)
    private val agents = object : AgentLink by FakeAgentLink(scope, FakeLink(scope)) {
        override fun open(pane: Long) = object : AgentSession {
            override val status = MutableStateFlow<AgentStatus>(AgentStatus.Finished)
            override val items = MutableStateFlow(emptyList<AgentItem>())
            override val ask = MutableStateFlow(null)
            override fun reply(text: String, failed: ((Unsent) -> Unit)?, done: () -> Unit) = Unit
            override suspend fun commands(): List<AgentCommand> = offered.also { asked++ }
            override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
            override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
            override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
            override fun detail(id: String) = Unit
            override fun restart() = Unit
            override fun close() = Unit
        }
    }

    private fun type(text: String) {
        compose.onNodeWithContentDescription("Reply").performTextReplacement(text)
        compose.settle()
    }

    private fun becomes(next: Workspace) {
        compose.runOnUiThread { workspace = next }
        compose.settle()
    }

    @Test
    fun `it is not offered what only the one before it knows`() {
        compose.show(dark = false) { AgentScreen(agents, workspace, pane, 0.dp, {}, {}, {}) }
        compose.settle()
        type("$")
        compose.onNodeWithText("\$tidy-up").assertIsDisplayed()
        type("")
        // The same one again knows the same.
        becomes(with("shell", Pane.Kind.Shell))
        becomes(with("codex"))
        type("$")
        assertEquals(1, asked)
        type("")
        offered = SampleCommands.all
        becomes(with("claude"))
        type("$")
        compose.onNodeWithTag("commands").assertDoesNotExist()
        type("/")
        compose.onNodeWithText("/changelog").assertIsDisplayed()
        assertEquals(2, asked)
    }
}
